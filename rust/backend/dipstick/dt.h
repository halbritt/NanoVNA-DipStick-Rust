// DipStick Lite declarations from NanoVNA-DipStick nanovna.h (GPL-3.0-or-later).
#pragma once
typedef struct {
  freq_t lo, hi;
  const char *name;
} dt_band_t;
#ifdef DT_V2
#define DT_BAND_COUNT     26   // with ADS-B 978 and 1090 (units that measure past 1 GHz)
#else
#define DT_BAND_COUNT     24
#endif
// Menu groups (index ranges in dt_bands)
#define DT_BAND_HF_FIRST    0   // 160m .. 10m
#define DT_BAND_VU_FIRST   10   // 6m, 2m, 1.25m, 70cm, 33cm, 23cm
#define DT_BAND_LORA_FIRST 16   // LoRa 433 / 868 / 915
#define DT_BAND_SVC_FIRST  19   // Airband, MURS, Marine, GMRS/FRS, CB (and ADS-B 978 / 1090 with DT_V2)
// Antenna Check operating mode: TARGET snaps to the midpoint of that
// mode's IARU segment for the current band and ITU region.
enum {
  DT_MODE_BAND = 0,   // whole-band center (default)
  DT_MODE_CW,
  DT_MODE_DIGI,
  DT_MODE_SSB,
  DT_MODE_AM,
  DT_MODE_FM,
  DT_MODE_COUNT
};
// ITU regions for band edges and MODE targets (IARU R1 / R2 / R3)
enum { DT_ITU_R1 = 1, DT_ITU_R2 = 2, DT_ITU_R3 = 3 };
extern const dt_band_t dt_bands[DT_BAND_COUNT];  // Region 2 base; use dt_band_lo/hi for edges
extern freq_t dt_target_freq;
extern int8_t dt_band;
extern int8_t dt_mode;
extern int8_t dt_itu;                        // DT_ITU_R1 .. DT_ITU_R3
void dt_enter(void);
int  dt_select_band(int b);
freq_t dt_band_lo(int b);                    // band edge for the current ITU region
freq_t dt_band_hi(int b);
freq_t dt_band_center(int b);
const char *dt_mode_name(int mode);
freq_t dt_mode_target(int band, int mode);   // 0 = mode not used on this band
void dt_mode_apply(void);                    // set dt_target_freq from band + mode
int  dt_mode_cycle(int dir);                 // next available mode, apply it
const char *dt_itu_name(int region);
void dt_itu_apply(int region);               // set region and refresh MODE target
int  dt_cal_repair(void);
#ifdef DT_DEBUG
void dt_logf(const char *fmt, ...);
#define DT_LOG(...) dt_logf(__VA_ARGS__)
#else
#define DT_LOG(...) do {} while (0)
#endif
void dt_tune_reset(void);
int  dt_tune_set(freq_t f);
void dt_tune_read(float *s, float *r, float *x);
int  dt_band_cal_slot(int b);
int  dt_any_cal_slot(void);
typedef struct {
  uint8_t flags;
  uint8_t stamp;
  float swr, r, x;
  freq_t f_dip, bw_lo, bw_hi;
} dt_result_t;
void  dt_analyze(dt_result_t *out);
float dt_swr_point(int i);
// DipStick settings kept in config._reserved (see dt_ui.c)
#define DT_CFG_FLAGS_RAW  config._reserved[1]
#define DT_FLAG_Z75       0x10      // SWR and Smith against 75 ohm instead of 50
float dt_port_z(void);
// Cable Check: analysis of an S11 sweep of a cable with its far end open (or shorted)
typedef struct {
  uint8_t flags;               // DT_CABLE_*
  float delay;                 // round-trip delay in seconds
  float loss_lo, loss_hi;      // one-way loss in dB at f_lo and f_hi
  freq_t f_lo, f_hi;
} dt_cable_t;
#define DT_CABLE_VALID   0x01
#define DT_CABLE_SHORT   0x02  // far end reads as a short (or a short in the cable)
#define DT_CABLE_LOADED  0x04  // far end terminated: an antenna or load is still on it
#define DT_CABLE_ALIAS   0x08  // too long for this sweep to measure
void dt_cable_analyze(dt_cable_t *c, freq_t f_lo, freq_t f_hi);
float dt_cable_loss_at(freq_t f);   // one-way loss (dB) at f in the last sweep
// Coax Test: velocity factor from a known length, impedance from open and short.
// dt_coaxtest_open sweeps the cable with its far end open (HF calibration, or the
// VHF/UHF one for short cables), keeps the reflection, and returns the slot it
// used (-1: no calibration). dt_coaxtest_z0 then sweeps the same range with the far
// end shorted: returns Z0 in ohms, 0 if it can't tell, -1 if the far end isn't
// shorted.
int   dt_coaxtest_open(dt_cable_t *c);
float dt_coaxtest_z0(dt_cable_t *c);
int  dt_cal_slot_for(freq_t lo, freq_t hi);
// One sweep point: reflection (gamma) and impedance R + jX in ohms
void  dt_point(int i, float *gr, float *gi, float *r, float *x);
// SWR and impedance R + jX at the sweep point nearest f
void  dt_at_freq(freq_t f, float *swr, float *r, float *x);
float dt_swr_at_freq(freq_t f);
