MEMORY {
 FLASH : ORIGIN = 0x08010000, LENGTH = 224K
 RAM : ORIGIN = 0x20000000, LENGTH = 96K
}
/* Keep the updater, original settings and DipStick calibration bank intact. */
ASSERT(__euninit <= ORIGIN(RAM) + LENGTH(RAM) - 16K, "Less than 16 KiB stack space");
