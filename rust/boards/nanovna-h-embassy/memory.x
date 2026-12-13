MEMORY
{
  FLASH : ORIGIN = 0x08000000, LENGTH = 96K
  RAM : ORIGIN = 0x20000000, LENGTH = 0x3ff0
}
ASSERT(!DEFINED(__vna_runtime_selected), "Unexpected retained board runtime");
ASSERT(_stack_start - __euninit >= 2304, "Insufficient space for MSP");
