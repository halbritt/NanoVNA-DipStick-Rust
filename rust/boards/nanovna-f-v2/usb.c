// Artery V2.2.x virtual_comport glue. Only the USB ISRs and the serial
// task (in a short critical section) access the controller state.
#include "at32f403a_407_conf.h"
#include "usb_conf.h"
#include "usbd_core.h"
#include "usbd_int.h"
#include "cdc_class.h"
#include "cdc_desc.h"

static usbd_core_type device;
extern void delay_ms(uint32_t);
void usb_delay_ms(uint32_t ms) { delay_ms(ms); }
void usb_usart_config(linecoding_type unused) { (void)unused; }
void fv_usb_init(void) {
  // The updater may have selected the internal oscillator for USB.
  crm_usb_clock_source_select(CRM_USB_CLOCK_SOURCE_PLL);
  usbd_core_init(&device, USB, &cdc_class_handler, &cdc_desc_handler, 0);
  usbd_connect(&device);
}
void fv_usb_irq(void) { usbd_irq_handler(&device); }
int fv_connected(void) { return device.conn_state == USB_CONN_STATE_CONFIGURED; }
_Static_assert(USBD_CDC_OUT_MAXPACKET_SIZE == 64, "USB RX buffer");
_Static_assert(USBD_CDC_IN_MAXPACKET_SIZE == 64, "USB TX buffer");
int fv_read(uint8_t *packet) {
  return fv_connected() ? usb_vcp_get_rxdata(&device, packet) : 0;
}
int fv_write(const uint8_t *packet, uint16_t length) {
  // Keep the buffer valid until the class has completed the IN transfer.
  static uint8_t tx[64] __attribute__((aligned(4)));
  if (!fv_connected() || length > sizeof tx) return 0;
  cdc_struct_type *cdc = device.class_handler->pdata;
  if (!cdc->g_tx_completed) return 0;
  for (unsigned i = 0; i < length; i++) tx[i] = packet[i];
  return usb_vcp_send_data(&device, tx, length) == SUCCESS;
}
