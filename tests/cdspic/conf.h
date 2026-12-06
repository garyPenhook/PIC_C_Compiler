/* A check that fails leaves its line number in `fail`; `count` says how many were reached. */
#ifndef CONF_H
#define CONF_H
volatile unsigned int fail, count, done;
#define CHECK(c) do { count++; if (!(c) && !fail) fail = __LINE__; } while (0)
#endif
