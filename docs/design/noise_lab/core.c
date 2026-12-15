// Hot loops for Vellum & Vector Python noise & feature prototyping lab:
// - DLA growth, Barnes (2014) priority-flood fill + D8 receivers, flow accumulation (from mtn_core.c)
// - Angle-of-repose thermal talus relaxation (for cliffs, plateau scarps, calderas, crater walls)
// - Fast 2D Perlin, fBm/billow, Musgrave ridged multifractal (with LOD pixel_span roll-off),
//   Worley cellular (F1, F2, nearest site), and spatially varying sparse Gabor wave packets.
#include <stdlib.h>
#include <math.h>
#include <stdint.h>

static uint64_t mix64(uint64_t x) {
    x = (x ^ (x >> 30)) * 0xbf58476d1ce4e5b9ULL;
    x = (x ^ (x >> 27)) * 0x94d049bb133111ebULL;
    return x ^ (x >> 31);
}

static inline double unit_from_u64(uint64_t x) {
    return (double)(x >> 11) * (1.0 / 9007199254740992.0);
}

static uint64_t rng_s = 88172645463325252ULL;
static inline uint64_t xrand(void) {
    rng_s ^= rng_s << 13;
    rng_s ^= rng_s >> 7;
    rng_s ^= rng_s << 17;
    return rng_s;
}
static inline double urand(void) {
    return (xrand() >> 11) * (1.0 / 9007199254740992.0);
}

static const int DX[8] = {1, 1, 0, -1, -1, -1, 0, 1};
static const int DY[8] = {0, 1, 1, 1, 0, -1, -1, -1};

/* Diffusion-limited aggregation on an n x n grid. */
int dla(int n, const double *stickp, const double *spawn_cdf, int nseeds, const int *seeds,
        int nparticles, int max_steps, uint64_t seed, int *parent, int *order) {
    rng_s = seed ? seed : 88172645463325252ULL;
    int N = n * n, count = 0, stuck = 0;
    long attempts = 0;
    for (int i = 0; i < N; i++) parent[i] = -2;
    for (int s = 0; s < nseeds; s++) {
        parent[seeds[s]] = -1;
        order[count++] = seeds[s];
    }
    while (stuck < nparticles && attempts < (long)nparticles * 60) {
        attempts++;
        double r = urand();
        int lo = 0, hi = N - 1;
        while (lo < hi) {
            int mid = (lo + hi) >> 1;
            if (spawn_cdf[mid] < r) lo = mid + 1;
            else hi = mid;
        }
        if (parent[lo] != -2) continue;
        int x = lo % n, y = lo / n;
        for (int step = 0; step < max_steps; step++) {
            int nb[8], k = 0;
            for (int d = 0; d < 8; d++) {
                int xx = x + DX[d], yy = y + DY[d];
                if (xx < 0 || yy < 0 || xx >= n || yy >= n) continue;
                int j = yy * n + xx;
                if (parent[j] != -2) nb[k++] = j;
            }
            int idx = y * n + x;
            if (k > 0 && urand() < stickp[idx]) {
                parent[idx] = nb[xrand() % k];
                order[count++] = idx;
                stuck++;
                break;
            }
            int d = (int)(xrand() & 7);
            int xx = x + DX[d], yy = y + DY[d];
            if (xx < 0 || yy < 0 || xx >= n || yy >= n) break;
            if (parent[yy * n + xx] != -2) continue;
            x = xx;
            y = yy;
        }
    }
    return count;
}

/* ---- binary min-heap for priority flood ---- */
typedef struct { double v; int i; } HN;
static void hpush(HN *h, int *sz, double v, int i) {
    int k = (*sz)++;
    h[k].v = v;
    h[k].i = i;
    while (k > 0) {
        int p = (k - 1) >> 1;
        if (h[p].v <= h[k].v) break;
        HN t = h[p]; h[p] = h[k]; h[k] = t;
        k = p;
    }
}
static HN hpop(HN *h, int *sz) {
    HN top = h[0];
    h[0] = h[--(*sz)];
    int k = 0;
    for (;;) {
        int l = 2 * k + 1, r = l + 1, m = k;
        if (l < *sz && h[l].v < h[m].v) m = l;
        if (r < *sz && h[r].v < h[m].v) m = r;
        if (m == k) break;
        HN t = h[m]; h[m] = h[k]; h[k] = t;
        k = m;
    }
    return top;
}

/* Priority-flood depression filling (Barnes 2014, epsilon variant) then steepest-descent receivers. */
void priority_flood(int H, int W, const double *h, double eps, double *filled, int *recv, double *rdist) {
    int N = H * W, sz = 0;
    HN *heap = (HN *)malloc(sizeof(HN) * (size_t)N);
    char *seen = (char *)calloc((size_t)N, 1);
    int *fp = (int *)malloc(sizeof(int) * (size_t)N);
    for (int y = 0; y < H; y++)
        for (int x = 0; x < W; x++)
            if (y == 0 || x == 0 || y == H - 1 || x == W - 1) {
                int i = y * W + x;
                filled[i] = h[i];
                seen[i] = 1;
                fp[i] = -1;
                hpush(heap, &sz, h[i], i);
            }
    while (sz > 0) {
        HN c = hpop(heap, &sz);
        int cx = c.i % W, cy = c.i / W;
        for (int d = 0; d < 8; d++) {
            int xx = cx + DX[d], yy = cy + DY[d];
            if (xx < 0 || yy < 0 || xx >= W || yy >= H) continue;
            int j = yy * W + xx;
            if (seen[j]) continue;
            seen[j] = 1;
            double v = h[j];
            double floor_v = filled[c.i] + eps;
            filled[j] = v > floor_v ? v : floor_v;
            fp[j] = c.i;
            hpush(heap, &sz, filled[j], j);
        }
    }
    for (int y = 0; y < H; y++)
        for (int x = 0; x < W; x++) {
            int i = y * W + x;
            if (y == 0 || x == 0 || y == H - 1 || x == W - 1) {
                recv[i] = -1;
                rdist[i] = 1.0;
                continue;
            }
            double best = 0.0;
            int bj = -1;
            double bd = 1.0;
            for (int d = 0; d < 8; d++) {
                int j = (y + DY[d]) * W + (x + DX[d]);
                double dist = (d & 1) ? 1.41421356 : 1.0;
                double s = (filled[i] - filled[j]) / dist;
                if (s > best) { best = s; bj = j; bd = dist; }
            }
            if (bj < 0) { bj = fp[i]; bd = 1.0; }
            recv[i] = bj;
            rdist[i] = bd;
        }
    free(heap);
    free(seen);
    free(fp);
}

/* Accumulate drainage area down single-receiver D8 tree. */
void accumulate(int N, const long *order_desc, const int *recv, double *A) {
    for (int k = 0; k < N; k++) {
        int i = (int)order_desc[k];
        int r = recv[i];
        if (r >= 0) A[r] += A[i];
    }
}

/* Freeman (1991) / Quinn (1991) Multi-Flow Direction (MFD) drainage accumulation + effective slope.
   order_desc: cell indices sorted strictly descending by priority-flood `filled` elevation.
   Distributes each cell's area A[i] across ALL downslope neighbors proportional to contour_w * slope^p_exp,
   eliminating 0/45/90-degree D8 grid rill artifacts on planar and zoomed slopes. */
void accumulate_mfd(int H, int W, const double *filled, const int *recv, const long *order_desc,
                    double p_exp, double *A, double *slope_out) {
    static const double CONTOUR[8] = {0.5, 0.35355339, 0.5, 0.35355339, 0.5, 0.35355339, 0.5, 0.35355339};
    int N = H * W;
    for (int k = 0; k < N; k++) {
        int i = (int)order_desc[k];
        int x = i % W, y = i / W;
        if (x == 0 || y == 0 || x == W - 1 || y == H - 1) {
            slope_out[i] = 0.0;
            continue;
        }
        double fi = filled[i];
        double w[8];
        double s[8];
        int j_idx[8];
        double w_sum = 0.0;
        double s_max = 0.0;
        for (int d = 0; d < 8; d++) {
            int j = (y + DY[d]) * W + (x + DX[d]);
            j_idx[d] = j;
            double diff = fi - filled[j];
            if (diff > 0.0) {
                double dist = (d & 1) ? 1.41421356237 : 1.0;
                double sl = diff / dist;
                s[d] = sl;
                if (sl > s_max) s_max = sl;
                double wd = CONTOUR[d] * pow(sl, p_exp);
                w[d] = wd;
                w_sum += wd;
            } else {
                w[d] = 0.0;
                s[d] = 0.0;
            }
        }
        slope_out[i] = s_max;
        if (w_sum > 1e-18) {
            double ai = A[i] / w_sum;
            for (int d = 0; d < 8; d++) {
                if (w[d] > 0.0) {
                    A[j_idx[d]] += ai * w[d];
                }
            }
        } else if (recv[i] >= 0) {
            A[recv[i]] += A[i];
        }
    }
}

/* Angle-of-repose thermal talus slumping: moves excess material above max_drop_per_cell
   (modulated by hardness R: harder rock holds steeper cliffs) downslope into talus aprons. */
void talus_relax(int H, int W, double *h, const double *hardness, double base_talus,
                 double hard_boost, double rate, int iters) {
    int N = H * W;
    double *delta = (double *)malloc(sizeof(double) * (size_t)N);
    for (int it = 0; it < iters; it++) {
        for (int i = 0; i < N; i++) delta[i] = 0.0;
        for (int y = 1; y < H - 1; y++) {
            for (int x = 1; x < W - 1; x++) {
                int i = y * W + x;
                double r_val = hardness ? hardness[i] : 0.0;
                double crit = base_talus * (1.0 + hard_boost * r_val);
                double max_excess = 0.0;
                double sum_excess = 0.0;
                double ex[8];
                for (int d = 0; d < 8; d++) {
                    int j = (y + DY[d]) * W + (x + DX[d]);
                    double dist = (d & 1) ? 1.41421356 : 1.0;
                    double diff = (h[i] - h[j]) - crit * dist;
                    if (diff > 0.0) {
                        ex[d] = diff;
                        sum_excess += diff;
                        if (diff > max_excess) max_excess = diff;
                    } else {
                        ex[d] = 0.0;
                    }
                }
                if (sum_excess > 1e-12) {
                    double move = 0.5 * rate * max_excess;
                    delta[i] -= move;
                    for (int d = 0; d < 8; d++) {
                        if (ex[d] > 0.0) {
                            int j = (y + DY[d]) * W + (x + DX[d]);
                            delta[j] += move * (ex[d] / sum_excess);
                        }
                    }
                }
            }
        }
        for (int i = 0; i < N; i++) h[i] += delta[i];
    }
    free(delta);
}

/* Exact continuous vector-segment + summit cross-profile and rock-hardness evaluator in world coordinates.
   Works at any zoom scale (1x, 5x, 25x, 125x) including off-window segments whose flanks reach into the frame,
   with zero raster resampling or EDT bucket quantization.
   segs: M x 6 array of (x0, y0, x1, y1, w0, w1) in world coordinates.
   peaks: P x 3 array of (px, py, ph) in world coordinates. */
static inline double prof_eval(double t, double smooth_age, double p_sharp) {
    if (t >= 1.0) return 0.0;
    if (t <= 0.0) return 1.0;
    double sharp_v = pow(1.0 - t, p_sharp);
    double u = 1.0 - t * t;
    double round_v = u * u;
    return (1.0 - smooth_age) * sharp_v + smooth_age * round_v;
}

void vector_ridge_hardness(int H, int W, double wx0, double wy0, double wx1, double wy1,
                           int M, const double *segs, int P, const double *peaks,
                           const double *nx_grid, const double *ny_grid,
                           double r0_world, double rp0_world, double lam_world,
                           double smooth_age, double asym_r,
                           double *S_out, double *Rh_out) {
    int N = H * W;
    for (int i = 0; i < N; i++) {
        S_out[i] = 0.0;
        Rh_out[i] = 0.0;
    }
    double dx_px = (W > 1) ? (wx1 - wx0) / (double)(W - 1) : 1.0;
    double dy_px = (H > 1) ? (wy1 - wy0) / (double)(H - 1) : 1.0;
    double max_mult = 1.0 + fabs(asym_r);

    for (int m = 0; m < M; m++) {
        const double *s = segs + m * 6;
        double ax = s[0], ay = s[1], bx = s[2], by = s[3], wa = s[4], wb = s[5];
        double wmax = wa > wb ? wa : wb;
        if (wmax <= 1e-6) continue;
        double reach = r0_world * (0.3 + 0.7 * wmax) * max_mult;
        double h_reach = lam_world * (0.4 + 0.6 * wmax) * 4.5;
        if (h_reach > reach) reach = h_reach;

        double minx = (ax < bx ? ax : bx) - reach;
        double maxx = (ax > bx ? ax : bx) + reach;
        double miny = (ay < by ? ay : by) - reach;
        double maxy = (ay > by ? ay : by) + reach;
        if (maxx < wx0 || minx > wx1 || maxy < wy0 || miny > wy1) continue;

        int c0 = (int)floor((minx - wx0) / dx_px);
        int c1 = (int)ceil((maxx - wx0) / dx_px);
        int r0 = (int)floor((miny - wy0) / dy_px);
        int r1 = (int)ceil((maxy - wy0) / dy_px);
        if (c0 < 0) c0 = 0;
        if (c1 >= W) c1 = W - 1;
        if (r0 < 0) r0 = 0;
        if (r1 >= H) r1 = H - 1;

        double vx = bx - ax, vy = by - ay;
        double l2 = vx * vx + vy * vy;
        for (int r = r0; r <= r1; r++) {
            double py = wy0 + (double)r * dy_px;
            for (int c = c0; c <= c1; c++) {
                double px = wx0 + (double)c * dx_px;
                double t = (l2 > 1e-18) ? (((px - ax) * vx + (py - ay) * vy) / l2) : 0.0;
                if (t < 0.0) t = 0.0;
                else if (t > 1.0) t = 1.0;
                double qx = ax + t * vx, qy = ay + t * vy;
                double rx = px - qx, ry = py - qy;
                double d = hypot(rx, ry);
                if (d > reach) continue;
                double w = wa + t * (wb - wa);
                int idx = r * W + c;
                double cos_a = (d > 1e-12) ? ((rx * nx_grid[idx] + ry * ny_grid[idx]) / d) : 0.0;
                double rad = r0_world * (0.3 + 0.7 * w) * (1.0 + asym_r * cos_a);
                if (rad > 1e-12 && d < rad) {
                    double sv = w * prof_eval(d / rad, smooth_age, 1.8);
                    if (sv > S_out[idx]) S_out[idx] = sv;
                }
                double hl = lam_world * (0.4 + 0.6 * w);
                if (hl > 1e-12) {
                    double hv = sqrt(w) * exp(-d / hl);
                    if (hv > Rh_out[idx]) Rh_out[idx] = hv;
                }
            }
        }
    }

    for (int p = 0; p < P; p++) {
        const double *pk = peaks + p * 3;
        double qx = pk[0], qy = pk[1], ph = pk[2];
        if (ph <= 1e-6) continue;
        double reach = rp0_world * (0.3 + 0.7 * ph) * max_mult;
        double h_reach = lam_world * (0.4 + 0.6 * ph) * 4.5;
        if (h_reach > reach) reach = h_reach;
        if (qx + reach < wx0 || qx - reach > wx1 || qy + reach < wy0 || qy - reach > wy1) continue;

        int c0 = (int)floor((qx - reach - wx0) / dx_px);
        int c1 = (int)ceil((qx + reach - wx0) / dx_px);
        int r0 = (int)floor((qy - reach - wy0) / dy_px);
        int r1 = (int)ceil((qy + reach - wy0) / dy_px);
        if (c0 < 0) c0 = 0;
        if (c1 >= W) c1 = W - 1;
        if (r0 < 0) r0 = 0;
        if (r1 >= H) r1 = H - 1;

        for (int r = r0; r <= r1; r++) {
            double py = wy0 + (double)r * dy_px;
            for (int c = c0; c <= c1; c++) {
                double px = wx0 + (double)c * dx_px;
                double rx = px - qx, ry = py - qy;
                double d = hypot(rx, ry);
                if (d > reach) continue;
                int idx = r * W + c;
                double cos_a = (d > 1e-12) ? ((rx * nx_grid[idx] + ry * ny_grid[idx]) / d) : 0.0;
                double rad = rp0_world * (0.3 + 0.7 * ph) * (1.0 + asym_r * cos_a);
                if (rad > 1e-12 && d < rad) {
                    double sv = ph * prof_eval(d / rad, smooth_age, 1.5);
                    if (sv > S_out[idx]) S_out[idx] = sv;
                }
                double hl = lam_world * (0.4 + 0.6 * ph);
                if (hl > 1e-12) {
                    double hv = sqrt(ph) * exp(-d / hl);
                    if (hv > Rh_out[idx]) Rh_out[idx] = hv;
                }
            }
        }
    }
}

/* ---- Seeded 2D gradient noise, fBm/billow, ridged, Worley, and Gabor ---- */
static inline double grad_sample(uint64_t seed, double x, double y) {
    int64_t ix = (int64_t)floor(x);
    int64_t iy = (int64_t)floor(y);
    double fx = x - (double)ix;
    double fy = y - (double)iy;
    double u = fx * fx * fx * (fx * (fx * 6.0 - 15.0) + 10.0);
    double v = fy * fy * fy * (fy * (fy * 6.0 - 15.0) + 10.0);
    double vals[2][2];
    for (int oy = 0; oy <= 1; oy++) {
        for (int ox = 0; ox <= 1; ox++) {
            uint64_t h = mix64(mix64((uint64_t)(ix + ox) ^ (seed << 1)) ^ (uint64_t)(iy + oy) ^ seed);
            double ang = unit_from_u64(h) * 6.28318530717958647692;
            double gx = cos(ang), gy = sin(ang);
            vals[oy][ox] = gx * (fx - (double)ox) + gy * (fy - (double)oy);
        }
    }
    double a = vals[0][0] + u * (vals[0][1] - vals[0][0]);
    double b = vals[1][0] + u * (vals[1][1] - vals[1][0]);
    return (a + v * (b - a)) * 1.41421356;
}

/* mode: 0 = signed fBm, 1 = billow |v|, 2 = Musgrave signal-weighted ridged multifractal.
   pixel_span > 0 smoothly rolls off octaves approaching Nyquist (matching atlas-chance::Fractal). */
void fractal_grid(int N, const double *xs, const double *ys, uint64_t seed,
                  double wavelength, int octaves, double lacunarity, double hurst,
                  double ridge_offset, double ridge_gain, int mode, double pixel_span,
                  double *out) {
    double gain = pow(lacunarity, -hurst);
    double rot_c[24], rot_s[24], off_x[24], off_y[24], lengths[24], weights[24];
    uint64_t seeds[24];
    int n_oct = octaves < 24 ? octaves : 24;
    double cur_len = wavelength, cur_w = 1.0, w_sum = 0.0;
    for (int o = 0; o < n_oct; o++) {
        uint64_t s = mix64(seed + (uint64_t)o * 0x9e3779b97f4a7c15ULL);
        seeds[o] = s;
        double ang = unit_from_u64(mix64(s ^ 1ULL)) * 6.28318530717958647692;
        rot_c[o] = cos(ang);
        rot_s[o] = sin(ang);
        off_x[o] = unit_from_u64(mix64(s ^ 2ULL)) * 37.0;
        off_y[o] = unit_from_u64(mix64(s ^ 3ULL)) * 37.0;
        lengths[o] = cur_len;
        weights[o] = cur_w;
        w_sum += cur_w;
        cur_len /= lacunarity;
        cur_w *= gain;
    }
    if (w_sum <= 0.0) w_sum = 1.0;

    for (int idx = 0; idx < N; idx++) {
        double x = xs[idx], y = ys[idx];
        double sum = 0.0;
        double signal_w = 1.0;
        for (int o = 0; o < n_oct; o++) {
            double pass = 1.0;
            if (pixel_span > 0.0) {
                double p = lengths[o] / (2.0 * pixel_span) - 1.0;
                if (p <= 0.0) break;
                if (p < 1.0) pass = p * p * (3.0 - 2.0 * p);
            }
            double rx = (rot_c[o] * x - rot_s[o] * y) / lengths[o] + off_x[o];
            double ry = (rot_s[o] * x + rot_c[o] * y) / lengths[o] + off_y[o];
            double v = grad_sample(seeds[o], rx, ry);
            if (mode == 2) {
                double sig = ridge_offset - fabs(v);
                if (sig < 0.0) sig = 0.0;
                sig = sig * sig * signal_w;
                sum += sig * weights[o] * pass;
                signal_w = sig * ridge_gain;
                if (signal_w > 1.0) signal_w = 1.0;
                if (signal_w < 0.0) signal_w = 0.0;
            } else {
                double val = (mode == 1) ? fabs(v) : v;
                sum += val * weights[o] * pass;
            }
        }
        out[idx] = sum / w_sum;
    }
}

/* Worley 2D cellular distances F1 and F2 in physical units (5x5 stencil matching atlas-chance::Cellular). */
void worley_grid(int N, const double *xs, const double *ys, uint64_t seed, double spacing,
                 double *f1_out, double *f2_out) {
    for (int idx = 0; idx < N; idx++) {
        double x = xs[idx] / spacing;
        double y = ys[idx] / spacing;
        int64_t ix = (int64_t)floor(x);
        int64_t iy = (int64_t)floor(y);
        double ux = x - (double)ix;
        double uy = y - (double)iy;
        double d1 = 1e30, d2 = 1e30;
        for (int dy = -2; dy <= 2; dy++) {
            for (int dx = -2; dx <= 2; dx++) {
                uint64_t h = mix64(mix64((uint64_t)(ix + dx) ^ (seed << 2)) ^ (uint64_t)(iy + dy) ^ seed);
                double jx = unit_from_u64(h);
                double jy = unit_from_u64(mix64(h + 0x9e3779b97f4a7c15ULL));
                double rx = (double)dx + jx - ux;
                double ry = (double)dy + jy - uy;
                double d = rx * rx + ry * ry;
                if (d < d1) { d2 = d1; d1 = d; }
                else if (d < d2) { d2 = d; }
            }
        }
        f1_out[idx] = sqrt(d1) * spacing;
        f2_out[idx] = sqrt(d2) * spacing;
    }
}

/* Spatially varying sparse Gabor convolution on an H x W grid over [x0..x1, y0..y1].
   bearing_grid[i] is direction normal to visible wave crests (radians), wavelength_grid[i] & amp_grid[i] per pixel. */
void gabor_grid(int H, int W, double x0, double y0, double x1, double y1,
                uint64_t seed, double sigma, double impulses_per_kernel,
                const double *bearing_grid, const double *wavelength_grid, const double *amp_grid,
                double *out) {
    double cell = 3.0 * sigma;
    double mean_imp = impulses_per_kernel;
    if (mean_imp > 24.0) mean_imp = 24.0;
    if (mean_imp < 0.5) mean_imp = 0.5;
    double dx_px = (W > 1) ? (x1 - x0) / (double)(W - 1) : 1.0;
    double dy_px = (H > 1) ? (y1 - y0) / (double)(H - 1) : 1.0;
    double norm = sqrt(mean_imp * 0.25);
    if (norm < 1e-6) norm = 1.0;

    for (int r = 0; r < H; r++) {
        double py = y0 + (double)r * dy_px;
        int64_t cy = (int64_t)floor(py / cell);
        for (int c = 0; c < W; c++) {
            double px = x0 + (double)c * dx_px;
            int64_t cx = (int64_t)floor(px / cell);
            double acc = 0.0;
            for (int oy = -1; oy <= 1; oy++) {
                for (int ox = -1; ox <= 1; ox++) {
                    uint64_t ch = mix64(mix64((uint64_t)(cx + ox) ^ (seed << 3)) ^ (uint64_t)(cy + oy) ^ seed);
                    int n_imp = (int)floor(mean_imp + (unit_from_u64(ch) - 0.5));
                    if (n_imp < 1) n_imp = 1;
                    for (int k = 0; k < n_imp; k++) {
                        uint64_t kh = mix64(ch + (uint64_t)(k + 1) * 0x9e3779b97f4a7c15ULL);
                        double ix = ((double)(cx + ox) + unit_from_u64(kh)) * cell;
                        double iy = ((double)(cy + oy) + unit_from_u64(mix64(kh ^ 1ULL))) * cell;
                        double rx = px - ix, ry = py - iy;
                        double r2 = rx * rx + ry * ry;
                        if (r2 >= cell * cell) continue;
                        int ic = (int)llround((ix - x0) / dx_px);
                        int ir = (int)llround((iy - y0) / dy_px);
                        if (ic < 0) ic = 0; else if (ic >= W) ic = W - 1;
                        if (ir < 0) ir = 0; else if (ir >= H) ir = H - 1;
                        int gidx = ir * W + ic;
                        double b = bearing_grid[gidx];
                        double wl = wavelength_grid[gidx];
                        if (wl < 1e-6) continue;
                        double amp = amp_grid[gidx];
                        double phase = unit_from_u64(mix64(kh ^ 2ULL)) * 6.28318530717958647692;
                        double dist = sqrt(r2);
                        double taper = 1.0 - dist / cell;
                        double env = exp(-0.5 * r2 / (sigma * sigma)) * (taper * taper);
                        double freq = 6.28318530717958647692 / wl;
                        acc += amp * env * cos(freq * (rx * cos(b) + ry * sin(b)) + phase);
                    }
                }
            }
            out[r * W + c] = acc / norm;
        }
    }
}
