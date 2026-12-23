# Peripheral programs

Twenty programs that are mostly register work, as firmware is, to see what the compiler makes of it. They are built for size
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

These nine build with cpic and XC8 for the PIC18F27Q10 and the PIC16F18076. The others use modules that only some parts have:

| Program | Parts | What it uses |
|---|---|---|
| `q41_dma.c` | 18F16Q41 | UART frames moved by DMA, CRC module, vectored interrupts, low-voltage detection |
| `q41_bus.c` | 18F16Q41 | I2C host with a byte count, a pressure sensor, SPI flash with the transfer counter, data EEPROM |
| `q41_motor.c` | 18F16Q41 | Three 16-bit PWMs, hall sensors, op amp and ADC for the current, comparator trip, a speed controller |
| `q41_meter.c` | 18F16Q41 | Signal measurement timer, NCO, logic cells, clock reference, results as text on UART2 |
| `k22_touch.c` | 18F46K22 | Touch keys with the CTMU, comparators and SR latch, enhanced PWM with steering, low-voltage detection |
| `k22_menu.c` | 18F46K22 | Character display on a port, a menu from tables of addresses, a clock from Timer1, sounder, relays |
| `f183_ir.c` | 16F18345 | Infrared remote: sent with the modulator, received with capture, learned codes in data EEPROM |
| `f131_clb.c` | 16F13145 | Configurable logic block, CRC of the program by the scanner, a row of flash, a DAC wave table |
| `f171_weigh.c` | 16F17146 | Weighing scale: op amp, differential ADC with averaging, 16-bit PWM, second EUSART |
| `f153_clock.c` | 16F15376 | Display on whole ports, calendar, serial commands, comparator, logic cell, wake from sleep |
| `modbus.c` | 18F27Q10, 18F46K22, 16F18076 | A Modbus RTU slave: EUSART, framing by a timer, CRC in software, registers and coils |

```sh
target/release/cpic benchmarks/periph/serial.c --device 18F27Q10 -o serial.hex --save-temps
```

Programs with delays need the clock: add `-D_XTAL_FREQ=32000000UL`, the setting of the sizes for the eleven newest programs below.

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

In 0.29.1 `bitbang.c` takes 808 bytes and 441 words; the others are the same.

Flash, cpic 0.29.1 and 0.30.0 (default options), and XC8 4.00 with `-Os`, for the eleven newest programs;
bytes on the PIC18, words on the PIC16:

| Program | Part | Before | After | XC8 |
|---|---|---|---|---|
| `q41_dma.c` | 18F16Q41 | 908 | 890 | 955 |
| `q41_bus.c` | 18F16Q41 | 1490 | 1480 | 1454 |
| `q41_motor.c` | 18F16Q41 | 1624 | 1620 | 1882 |
| `q41_meter.c` | 18F16Q41 | 1234 | 1234 | 1588 |
| `k22_touch.c` | 18F46K22 | 804 | 802 | 899 |
| `k22_menu.c` | 18F46K22 | 1288 | 1024 | 1223 |
| `modbus.c` | 18F27Q10 | 1124 | 1112 | 1146 |
| `modbus.c` | 18F46K22 | 1110 | 1098 | 1136 |
| `modbus.c` | 16F18076 | 616 | 580 | 587 |
| `f183_ir.c` | 16F18345 | 558 | 501 | 520 |
| `f131_clb.c` | 16F13145 | 462 | 452 | 481 |
| `f171_weigh.c` | 16F17146 | 727 | 708 | 805 |
| `f153_clock.c` | 16F15376 | 684 | 675 | 790 |

The same on the first nine:

| Program | 18F27Q10 before | after | XC8 | 16F18076 before | after | XC8 |
|---|---|---|---|---|---|---|
| `init.c` | 252 | 252 | 306 | 139 | 139 | 164 |
| `serial.c` | 672 | 658 | 816 | 448 | 439 | 475 |
| `analog.c` | 672 | 670 | 818 | 396 | 373 | 436 |
| `spi_lcd.c` | 790 | 740 | 970 | 463 | 451 | 481 |
| `nvm_log.c` | 692 | 688 | 762 | 412 | 406 | 428 |
| `power.c` | 528 | 528 | 606 | 323 | 321 | 376 |
| `meter.c` | 774 | 774 | 988 | 507 | 494 | 574 |
| `bitbang.c` | 808 | 804 | 902 | 441 | 428 | 497 |
| `panel.c` | 940 | 930 | 1214 | 617 | 611 | 673 |

Flash, cpic 0.30.0 and 0.31.0 (default options), for the programs that changed:

| Program | Part | Before | After |
|---|---|---|---|
| `bitbang.c` | 16F18076 | 428 | 415 |
| `f131_clb.c` | 16F13145 | 452 | 442 |
| `f153_clock.c` | 16F15376 | 675 | 669 |
| `f171_weigh.c` | 16F17146 | 708 | 699 |
| `f183_ir.c` | 16F18345 | 501 | 497 |
| `k22_menu.c` | 18F46K22 | 1024 | 1016 |
| `meter.c` | 16F18076 | 494 | 492 |
| `modbus.c` | 16F18076 | 580 | 566 |
| `modbus.c` | 18F27Q10 | 1112 | 1102 |
| `modbus.c` | 18F46K22 | 1098 | 1088 |
| `nvm_log.c` | 16F18076 | 406 | 399 |
| `panel.c` | 16F18076 | 611 | 596 |
| `q41_bus.c` | 18F16Q41 | 1480 | 1404 |
| `q41_meter.c` | 18F16Q41 | 1234 | 1216 |
| `q41_motor.c` | 18F16Q41 | 1620 | 1610 |
| `serial.c` | 16F18076 | 439 | 431 |
| `serial.c` | 18F27Q10 | 658 | 656 |
| `spi_lcd.c` | 16F18076 | 451 | 432 |
| `spi_lcd.c` | 18F27Q10 | 740 | 736 |
