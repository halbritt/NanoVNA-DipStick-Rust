// SPDX-License-Identifier: GPL-3.0-or-later
// F072 integration of DipStick Lite 0.15. Only the main thread calls this UI.
// Interrupts post inputs to Rust. Nothing here holds a borrow across events.
#ifdef EMBASSY_F072
#include "panel.h"
#else
#include "ch.h"
#include "hal.h"
#include "nanovna.h"
#include "hardware.h"
#include "vna_math.h"
#endif
#include <string.h>
#include <stdlib.h>
#include <stddef.h>
#include "dt.h"

#define __DT_ANALYZER__
#define DT_LITE_VERSION "Lite 0.15"
#define DT_HOT __attribute__((optimize("O2")))
#define MEASURE_UPD_SWEEP 1
_Static_assert(sizeof(properties_t) == 4252 && offsetof(properties_t, _cal_data) == 208, "F072 calibration ABI");
_Static_assert(SWEEP_POINTS_MAX == 101 && SPI_BUFFER_SIZE == 2048, "F072 buffers");

// Pointers are supplied together by Rust and valid only in lite_event.
// The C side suspends all accesses to state during each Rust call.
typedef struct {
  void *radio, *state;
  properties_t *props;
  config_t *cfg;
  float (*samples)[SWEEP_POINTS_MAX][2];
  pixel_t *pixels;
} Context;
static const Context *ctx;
#define current_props (*ctx->props)
#define measured (ctx->samples)
#define config (*ctx->cfg)
#define spi_buffer (ctx->pixels)
#ifdef EMBASSY_F072
static int battery_read(void) { int mv = battery_mv(); return mv < 100 ? -1 : mv + (int16_t)config._vbat_offset; }
#endif
#define get_sweep_frequency(kind) (frequency0 + (frequency1-frequency0)/2)
extern void rust_lcd(void *, int, int, int, int, int, const pixel_t *);
extern void rust_rotate(void *, uint8_t);
extern void rust_grid(const Context *);
extern uint32_t rust_frequency(const Context *, uint16_t);
extern const properties_t *rust_slot(const Context *, uint32_t);
extern bool rust_load(const Context *, uint32_t);
extern bool rust_save(const Context *, uint32_t);
extern bool rust_config(const Context *);
extern bool rust_standard(const Context *, uint16_t);
extern bool rust_finish(const Context *);
extern void rust_cancel(const Context *);
extern bool rust_cable(const Context *);
extern void vna_dfu(void);
static void lite_touch_start(void);
static bool failed;

pixel_t background_color;
void lcd_fill(int x, int y, int w, int h) {
  rust_lcd(ctx->radio, x, y, w, h, background_color, NULL);
}
void lcd_bulk(int x, int y, int w, int h) {
  rust_lcd(ctx->radio, x, y, w, h, 0, spi_buffer);
}
void lcd_set_rotation(uint8_t r) { rust_rotate(ctx->radio, r); }
freq_t getFrequency(uint16_t i) { return rust_frequency(ctx, i); }
freq_t getFrequencyStep(void) { return (frequency1-frequency0)/(sweep_points-1); }
void set_sweep_points(uint16_t n) {
  sweep_points = n;
  rust_grid(ctx);
}
void set_sweep_frequency(uint16_t t, freq_t f) {
  if (t == ST_START || t == ST_CW || f < frequency0) frequency0 = f;
  if (t == ST_STOP || t == ST_CW || f > frequency1) frequency1 = f;
  rust_grid(ctx);
}
const properties_t *get_properties(uint32_t slot) { return rust_slot(ctx, slot); }
int load_properties(uint32_t slot) {
  if (rust_load(ctx, slot)) return 0;
  cal_status = 0;
  failed = true;
  return -1;
}
int caldata_save(uint32_t slot) { return rust_save(ctx, slot) ? 0 : -1; }
int config_save(void) {
  if (rust_config(ctx)) return 0;
  failed = true;
  return -1;
}
bool lite_collect(uint16_t type) {
  if (rust_standard(ctx, type)) return true;
  failed = true;
  return false;
}
static bool lite_finish(void) { return rust_finish(ctx); }
static void lite_cancel(void) { rust_cancel(ctx); }
static bool dt_sweep_now(freq_t lo, freq_t hi, uint16_t n) {
  frequency0 = lo;
  frequency1 = hi;
  set_sweep_points(n);
  if (rust_cable(ctx)) return true;
  failed = true;
  return false;
}

static void dt_rereference(const float *v, float *out);
static float swr(int i, const float *v) {
  (void)i;
  float g[2];
  dt_rereference(v, g);
  float m = vna_sqrtf(g[0]*g[0]+g[1]*g[1]);
  return m > 0.99f ? __builtin_inff() : (1+m)/(1-m);
}
static float impedance_scale(const float *v) {
  float r = 1-v[0], d = r*r+v[1]*v[1];
  return 100.0f / (d < 1e-12f ? 1e-12f : d);
}
static float resistance(int i, const float *v) {
  (void)i;
  return (1-v[0])*impedance_scale(v)-50;
}
static float reactance(int i, const float *v) {
  (void)i;
  return v[1]*impedance_scale(v);
}
#include "dt_analyzer.c"
#include "dtl_ui.c"

// Resistive panel drive sequence from NanoVNA-D ui.c. Poll only between
// points. A held touch must release before it can activate another row.
#ifndef EMBASSY_F072
static int touch_measure_y(void) {
  // drive low to high on X line (coordinates from top to bottom)
  palClearPad(GPIOB, GPIOB_XN);

  // open Y line (At this state after touch_prepare_sense)
  palSetPadMode(GPIOA, GPIOA_YP, PAL_MODE_INPUT_ANALOG);   // <- ADC_TOUCH_Y channel

  return adc_single_read(ADC_TOUCH_Y);
}

static int touch_measure_x(void) {
  // drive high to low on Y line (coordinates from left to right)
  palSetPad(GPIOB, GPIOB_YN);
  palClearPad(GPIOA, GPIOA_YP);
  // Set Y line as output
  palSetPadMode(GPIOB, GPIOB_YN, PAL_MODE_OUTPUT_PUSHPULL);
  palSetPadMode(GPIOA, GPIOA_YP, PAL_MODE_OUTPUT_PUSHPULL);
  // Set X line as input
  palSetPadMode(GPIOB, GPIOB_XN, PAL_MODE_INPUT);        // Hi-z mode
  palSetPadMode(GPIOA, GPIOA_XP, PAL_MODE_INPUT_ANALOG); // <- ADC_TOUCH_X channel
  return adc_single_read(ADC_TOUCH_X);
}
// Manually measure touch event
static inline int
touch_status(void)
{
  return adc_single_read(ADC_TOUCH_Y) > TOUCH_THRESHOLD;
}

static void touch_prepare_sense(void) {
  // Set Y line as input
  palSetPadMode(GPIOB, GPIOB_YN, PAL_MODE_INPUT);          // Hi-z mode
  palSetPadMode(GPIOA, GPIOA_YP, PAL_MODE_INPUT_PULLDOWN); // Use pull
  // drive high on X line (for touch sense on Y)
  palSetPad(GPIOB, GPIOB_XN);
  palSetPad(GPIOA, GPIOA_XP);
  // force high X line
  palSetPadMode(GPIOB, GPIOB_XN, PAL_MODE_OUTPUT_PUSHPULL);
  palSetPadMode(GPIOA, GPIOA_XP, PAL_MODE_OUTPUT_PUSHPULL);
}

#endif
static uint8_t touch_step;
static int16_t first[2];
static bool down;

static void target(int x, int y) {
  l_fill(0, 0, LCD_WIDTH, LCD_HEIGHT, C_BG);
  l_fill(x-10, y-1, 21, 3, C_ACCENT);
  l_fill(x-1, y-10, 3, 21, C_ACCENT);
  l_text(32, 100, 0, 2, C_TEXT, C_BG, "Tap the cross");
  l_text(32, 140, 0, 1, C_MUTED, C_BG, "Push to cancel");
}

static void lite_touch_start(void) {
  touch_step = 1;
  lcd_set_rotation(0);
  target(16, 16);
}

static int axis(int v, int a, int b, int max) {
  int pos = 16 + (v-a)*(max-32)/(b-a);
  return pos < 0 ? 0 : pos > max ? max : pos;
}

static void poll_touch(void) {
  if (!touch_status()) { down = false; return; }
  if (down) return;
  int y = touch_measure_y();
  int x = touch_measure_x();
  touch_prepare_sense();
  if (!touch_status()) return;
  down = true;
  int16_t *p = config._touch_cal;
  if (touch_step == 1) {
    first[0] = x;
    first[1] = y;
    target(303, 223);
    touch_step = 2;
  } else if (touch_step == 2) {
    if (abs(x-first[0]) > 500 && abs(y-first[1]) > 500) {
      p[0] = first[0]; p[1] = first[1]; p[2] = x; p[3] = y;
      config_save();
    } else failed = true;
    touch_step = 0;
    dtl_ui_landscape(false);
  } else if (abs(p[2]-p[0]) > 500 && abs(p[3]-p[1]) > 500) {
    x = axis(x,p[0],p[2],319);
    y = axis(y,p[1],p[3],239);
    if (L_CFG_FLAGS & L_FLAG_ROT_ALT) l_touch(y,319-x);
    else l_touch(239-y,x);
  }
}

// 0 poll, 1/2 jog, 3 select, 4 back, 5 completed sweep, 6 boot,
// 7 host takeover, 8 acquisition fault, 9/10 auto-repeat.
uint32_t lite_event(const Context *borrow, uint32_t event) {
  ctx = borrow;
  failed = false;
  if (event == 6) {
    touch_prepare_sense();
    dt_ui_start();
  } else if (event == 7) {
    dt_coax_slot = -1;
    L.have = false;
    l_go(LV_MENU, LM_CHECK);
  } else if (event == 8) {
    failed = true;
    l_go(LV_MENU, LM_CHECK);
  } else if (event == 0) poll_touch();
  else if (touch_step) {
    if (event == 3 || event == 4) {
      touch_step = 0;
      dtl_ui_landscape(false);
    }
  } else if (event == 3) l_select();
  else if (event == 4) l_back();
  else if (event == 1 || event == 2 || event == 9 || event == 10) {
    int d = (event & 1) ? -1 : 1;
    if (L_CFG_FLAGS & L_FLAG_ROT_ALT) d = -d;
    if (L_CFG_FLAGS & L_FLAG_JOG_REV) d = -d;
    if (event < 9 || (L.view != LV_CHECK && L.view != LV_CABLE)) l_move(d);
  }
  if (!touch_step) dt_ui_draw(event == 5 ? REDRAW_PLOT : 0);
  if (failed) {
    l_fill(0, 254, L_W, 26, C_BAD);
    l_text(8, 260, 0, 1, C_BG, C_BAD, "Operation failed - retry");
  }
  ctx = NULL;
  bool live = L.view == LV_CHECK || L.view == LV_TUNE || L.view == LV_CHART ||
              (L.view == LV_HF && L.hf_ok);
  return (live ? 1u : 0u) | (touch_step || L.view == LV_CAL_STEP ? 2u : 0u);
}
