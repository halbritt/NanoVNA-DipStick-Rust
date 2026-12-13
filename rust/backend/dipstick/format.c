// SPDX-License-Identifier: GPL-3.0-or-later
// Bounded formatter for the small set of conversions used by dtl_ui.c.
#include <stdarg.h>
#include <stdint.h>
#include <math.h>
int plot_printf(char *dst, int size, const char *fmt, ...) {
  if (size <= 0) return 0;
  int n = 0;
  va_list ap;
  va_start(ap, fmt);
  #define PUT(c) do { if (n < size-1) dst[n++] = (c); } while (0)
  while (*fmt && n < size-1) {
    char c = *fmt++;
    if (c!='%') { PUT(c); continue; }
    unsigned precision = 0, scale = 1;
    if (*fmt=='.') {
      ++fmt;
      precision = *fmt++-'0';
      for (unsigned i=0; i<precision; ++i) scale*=10;
    }
    c = *fmt++;
    if (c=='s') {
      const char *s=va_arg(ap,const char *);
      while (*s && n<size-1) dst[n++]=*s++;
    } else if (c=='c') {
      int value=va_arg(ap,int);
      PUT(value);
    } else if (c=='%') {
      PUT('%');
    } else {
      uint32_t value;
      if (c=='f') {
        float v=(float)va_arg(ap,double);
        if (v<0) { PUT('-'); v=-v; }
        v = v*scale+0.5f;
        if (!(v < 4294967296.0f)) { PUT('-'); PUT('-'); continue; }
        value=(uint32_t)v;
      } else if (c=='d') {
        int i=va_arg(ap,int);
        if (i<0) PUT('-');
        value=i<0 ? 0u-(unsigned)i : (unsigned)i;
      } else value=va_arg(ap,unsigned);
      char digits[12];
      unsigned count=0;
      do {
        digits[count++]=(char)('0'+value%10);
        value/=10;
        if (precision && count==precision) digits[count++]='.';
      } while (value || count<=precision+(precision!=0));
      while (count && n<size-1) dst[n++]=digits[--count];
    }
  }
  va_end(ap);
  dst[n]=0;
  return n;
}
