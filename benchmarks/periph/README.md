# Peripheral programs

Nine programs that are mostly register work, as firmware is, to see what the compiler makes of it. They are built for size
only, not run: the results depend on hardware.

| Program | What it uses |
|---|---|
| `init.c` | Port and pin selection set-up, timers, interrupts |
| `serial.c` | EUSART with interrupt buffers, I2C |
| `analog.c` | ADC, voltage reference, comparator, capture/compare, PWM |
| `spi_lcd.c` | SPI flash and a display with a font table |
| `nvm_log.c` | Settings and an event log in data EEPROM, a checksum, reset causes, watchdog |
| `power.c` | Complementary outputs with dead time, zero-cross detection, DAC, logic cells, a timer |
| `meter.c` | ADC averaging in hardware, timer gate, a tone output, a pulse count |
| `bitbang.c` | One-wire thermometer, LED strip, shift registers and a keypad on port pins |
| `panel.c` | Pin-change interrupts, rotary encoder, multiplexed digits, second EUSART, I2C clock |

They build with cpic and XC8 for the PIC18F27Q10 and the PIC16F18076:

```sh
target/release/cpic benchmarks/periph/serial.c --device 18F27Q10 -o serial.hex --save-temps
```

Flash, cpic 0.27.1 and the version after it (default options); bytes on the PIC18, words on the PIC16:

| Program | 18F27Q10 before | after | 16F18076 before | after |
|---|---|---|---|---|
| `init.c` | 258 | 252 | 144 | 139 |
| `serial.c` | 728 | 672 | 483 | 452 |
| `analog.c` | 714 | 680 | 428 | 407 |
| `spi_lcd.c` | 814 | 794 | 552 | 471 |

Flash, cpic 0.28.0 and 0.29.0, and XC8 4.00 with `-Os` for the five newer programs:

| Program | 18F27Q10 before | after | XC8 | 16F18076 before | after | XC8 |
|---|---|---|---|---|---|---|
| `init.c` | 252 | 252 | | 139 | 139 | |
| `serial.c` | 672 | 672 | | 452 | 448 | |
| `analog.c` | 680 | 672 | | 407 | 396 | |
| `spi_lcd.c` | 794 | 790 | | 471 | 463 | |
| `nvm_log.c` | 790 | 692 | 762 | 495 | 412 | 428 |
| `power.c` | 532 | 528 | 606 | 326 | 323 | 376 |
| `meter.c` | 778 | 774 | 988 | 518 | 507 | 574 |
| `bitbang.c` | 880 | 864 | 902 | 458 | 448 | 497 |
| `panel.c` | 940 | 940 | 1214 | 632 | 617 | 673 |

After 0.29.0 `bitbang.c` takes 808 bytes and 441 words; the others are the same.
