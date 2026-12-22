# Peripheral programs

Four programs that are mostly register work, as firmware is, to see what the compiler makes of it. They are built for size
only, not run: the results depend on hardware.

| Program | What it uses |
|---|---|
| `init.c` | Port and pin selection set-up, timers, interrupts |
| `serial.c` | EUSART with interrupt buffers, I2C |
| `analog.c` | ADC, voltage reference, comparator, capture/compare, PWM |
| `spi_lcd.c` | SPI flash and a display with a font table |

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
