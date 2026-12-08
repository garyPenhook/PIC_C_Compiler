// A sensor data logger: sample, filter, linearise, watch for alarms, log, and every eighth tick send a frame and a line.
#include <xc.h>
#include "sensor.h"
#include "filter.h"
#include "calib.h"
#include "alarm.h"
#include "logbuf.h"
#include "frame.h"
#include "textfmt.h"

#pragma config FEXTOSC = OFF, RSTOSC = HFINTOSC_64MHZ, WDTE = OFF

#define TICKS 400

volatile u16 res[12];
volatile u8 done;

static u16 now[CHANNELS];

int main(void)
{
    u16 tick;
    u16 frame_sum = 0;
    u16 line_sum = 0;
    u8 mask = 0;
    u8 i;

    sensor_init(0xACE1);
    filter_init();
    alarm_init();
    log_init();

    for (tick = 0; tick < TICKS; tick++) {
        for (i = 0; i < CHANNELS; i++) {
            u16 v = calib_apply(i, filter_step(i, sensor_read(i, tick)));
            now[i] = v;
            mask = alarm_update(i, v);
            log_put(tick, i, v);
        }
        if ((tick & 7) == 7) {
            frame_build(now, mask);
            for (i = 0; i < frame_length; i++)
                frame_sum = (u16)(frame_sum << 3) + (frame_sum >> 13) + frame_bytes[i];
            text_clear();
            for (i = 0; i < CHANNELS; i++) {
                text_number(now[i]);
                text_char(',');
            }
            text_number(tick);
            line_sum ^= text_sum() + line_sum;
        }
    }

    res[0] = frame_sum;
    res[1] = line_sum;
    res[2] = alarm_changes;
    res[3] = log_digest();
    res[4] = (u16)log_total();
    res[5] = (u16)(log_total() >> 16);
    res[6] = log_min(0);
    res[7] = log_max(0);
    res[8] = log_min(1);
    res[9] = log_max(1);
    res[10] = log_min(2);
    res[11] = log_max(2);
    done = 1;
    return 0;
}
