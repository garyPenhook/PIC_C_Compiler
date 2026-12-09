// results: res:64/4
// expect: res[0]=30435 res[1]=3152405867 res[2]=3250774640 res[3]=3495846448 res[4]=1739114 res[5]=127908032 res[6]=3357004942 res[7]=9180 res[8]=315626 res[9]=78 res[10]=3449475 res[11]=151090478 res[12]=127176 res[13]=817 res[14]=266023 res[15]=131080
// no-oracle
// The benchmark program of benchmarks/bench.c, run in the simulator: every result must be the one the host build
// (`cc -DHOST benchmarks/bench.c`) prints, so that a size optimisation cannot change what the program computes.
#include "../../benchmarks/bench.c"
