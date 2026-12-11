// results: res:48/2 buf:64/1
// expect: res[0]=4596 res[1]=50727 res[2]=26653 res[3]=63504 res[4]=1026 res[5]=1 res[6]=15368 res[7]=45210 res[8]=17403 res[9]=14909 res[10]=31527 res[11]=1 res[12]=53305 res[13]=52661 res[14]=4711 res[15]=60327 res[16]=44658 res[17]=44658 res[18]=1 buf[0]=238 buf[3]=0 buf[22]=0 buf[23]=238 buf[30]=7 buf[37]=0 buf[38]=10 buf[40]=12 buf[41]=238
// memset, memcpy and memmove: constant and run-time sizes (0, 1, 10, 255, 256, 300), a source in program memory, overlap in
// both directions, and the value returned.
#include <string.h>
#include <stdint.h>
unsigned char a[300], b[300], buf[64];
const unsigned char rom[20] = {9, 8, 7, 6, 5, 4, 3, 2, 1, 0, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19};
volatile unsigned int res[24];
volatile unsigned int vn;

static unsigned int sum(const unsigned char *p, unsigned int n)
{
    unsigned int s = 0, i;
    for (i = 0; i < n; i++) s = s * 3 + p[i] + 1;
    return s;
}

int main(void)
{
    unsigned int i;
    for (i = 0; i < 300; i++) b[i] = (unsigned char)(i * 7 + 1);
    memset(a, 0xFF, sizeof a);
    memset(a, 0, 10);                    res[0] = sum(a, 12);
    memset(a + 20, 0x5A, 255);           res[1] = sum(a + 15, 280);
    vn = 256; memset(a, 0x11, vn);       res[2] = sum(a, 300);
    vn = 0; memset(a, 0x22, vn);         res[3] = sum(a, 20);
    vn = 1; memset(a + 1, 0x33, vn);     res[4] = sum(a, 4);
    res[5] = (memset(buf, 1, 5) == buf);
    memcpy(a, b, 16);                    res[6] = sum(a, 20);
    vn = 300; memcpy(a, b, vn);          res[7] = sum(a, 300);
    memcpy(a, rom, 20);                  res[8] = sum(a, 22);
    vn = 20; memcpy(a + 3, rom, vn);     res[9] = sum(a, 26);
    vn = 0; memcpy(a, b, vn);            res[10] = sum(a, 8);
    res[11] = (memcpy(buf, rom, 3) == buf);
    memcpy(a, b, 100);
    memmove(a + 5, a, 50);               res[12] = sum(a, 70);   /* the destination above the source */
    memcpy(a, b, 100);
    memmove(a, a + 7, 60);               res[13] = sum(a, 70);   /* below */
    memcpy(a, b, 100);
    vn = 40; memmove(a + 1, a, vn);      res[14] = sum(a, 50);
    memcpy(a, b, 100);
    vn = 40; memmove(a, a + 1, vn);      res[15] = sum(a, 50);
    memmove(a, a, 10);                   res[16] = sum(a, 12);
    vn = 0; memmove(a + 2, a, vn);       res[17] = sum(a, 12);
    res[18] = (memmove(buf, a, 4) == buf);
    for (i = 0; i < 64; i++) buf[i] = 0xEE;
    memset(buf + 3, 0, 20); memcpy(buf + 30, rom + 2, 11);
    return 0;
}
