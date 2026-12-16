/* The arithmetic of `_Complex`: each routine takes the addresses of its complex operands and of the result, real part
   first. A real operand is passed by value and takes no part in the other half. */
static void __cx_add(float *r, float *a, float *b) { r[0] = a[0] + b[0]; r[1] = a[1] + b[1]; }
static void __cx_sub(float *r, float *a, float *b) { r[0] = a[0] - b[0]; r[1] = a[1] - b[1]; }
static void __cx_addr(float *r, float *a, float s) { r[0] = a[0] + s; r[1] = a[1]; }
static void __cx_subr(float *r, float *a, float s) { r[0] = a[0] - s; r[1] = a[1]; }
static void __cx_rsub(float *r, float *a, float s) { r[0] = s - a[0]; r[1] = -a[1]; }
static void __cx_mulr(float *r, float *a, float s) { r[0] = a[0] * s; r[1] = a[1] * s; }
static void __cx_divr(float *r, float *a, float s) { r[0] = a[0] / s; r[1] = a[1] / s; }
static void __cx_neg(float *r, float *a) { r[0] = -a[0]; r[1] = -a[1]; }
static unsigned char __cx_eq(float *a, float *b) { return a[0] == b[0] && a[1] == b[1]; }

static void __cx_mul(float *r, float *a, float *b)
{
    r[0] = a[0] * b[0] - a[1] * b[1];
    r[1] = a[0] * b[1] + a[1] * b[0];
}

/* Smith's method: no intermediate is the square of a part of the divisor. */
static void __cx_div(float *r, float *a, float *b)
{
    float c = b[0], d = b[1], t, n;
    if (c == 0.0f && d == 0.0f) {
        r[0] = a[0] / c;
        r[1] = a[1] / c;
    } else if ((c < 0.0f ? -c : c) >= (d < 0.0f ? -d : d)) {
        t = d / c;
        n = c + d * t;
        r[0] = (a[0] + a[1] * t) / n;
        r[1] = (a[1] - a[0] * t) / n;
    } else {
        t = c / d;
        n = c * t + d;
        r[0] = (a[0] * t + a[1]) / n;
        r[1] = (a[1] * t - a[0]) / n;
    }
}
