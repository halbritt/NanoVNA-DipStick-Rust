// SPDX-License-Identifier: GPL-3.0-or-later
// F072 wire layout shared with vna-core/src/storage/format.rs. Only expose
// fields used by the DipStick screens. The Rust board owns the peripherals.
#pragma once
#include <stdint.h>
#include <stdbool.h>
#include <math.h>
typedef uint32_t freq_t;
typedef uint16_t pixel_t;
#define SPI_BUFFER_SIZE 2048
#define SWEEP_POINTS_MAX 101
#define LCD_WIDTH 320
#define LCD_HEIGHT 240
#define RGB565(r,g,b) ((((g)&0x1c)<<11) | (((b)&0xf8)<<5) | ((r)&0xf8) | (((g)&0xe0)>>5))
#define RGBHEX(x) RGB565((x)>>16,(x)>>8,(x))
enum { ST_START, ST_STOP, ST_CENTER, ST_CW };
enum { CAL_LOAD, CAL_OPEN, CAL_SHORT, CAL_THRU, CAL_ISOLN };
#define CALSTAT_APPLY (1<<8)
typedef struct {
  uint32_t magic, _frequency0, _frequency1, _cal_frequency0, _cal_frequency1, step;
  uint16_t mode, _sweep_points;
  uint8_t control[6];
  uint16_t _cal_points, _cal_status;
  uint8_t traces[114], _reserved, settings[55];
  float _cal_data[5][SWEEP_POINTS_MAX][2];
  uint32_t checksum;
} properties_t;
typedef struct {
  uint32_t header[3];
  int16_t _touch_cal[4];
  uint16_t mode, dac, _vbat_offset;
  uint8_t settings[82], _band_mode, _reserved[3];
  uint32_t checksum;
} config_t;
_Static_assert(sizeof(config_t)==116, "config ABI");
#define frequency0 current_props._frequency0
#define frequency1 current_props._frequency1
#define sweep_points current_props._sweep_points
#define cal_status current_props._cal_status
#define cal_data current_props._cal_data
#define vna_isinff(x) __builtin_isinf(x)
float vna_atan2f(float, float);
float vna_sqrtf(float);
float vna_log10f_x_10(float);
int plot_printf(char *, int, const char *, ...);
int touch_status(void);
int touch_measure_y(void);
int touch_measure_x(void);
void touch_prepare_sense(void);
int battery_mv(void);
#define adc_vbat_read() battery_read()
#define SAVEAREA_MAX 5
#define VNA_PI 3.14159265358979323846f
#define SWEEP_POINTS_MIN 21
#define FREQUENCY_MIN 600
#define FREQUENCY_MAX 2000000000U
#define REDRAW_PLOT 1
#define cal_frequency0 current_props._cal_frequency0
#define cal_frequency1 current_props._cal_frequency1
#define cal_sweep_points current_props._cal_points
