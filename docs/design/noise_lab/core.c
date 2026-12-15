#include <stdlib.h>
#include <math.h>
#include <stdint.h>

static const int DX[8] = {1, 1, 0, -1, -1, -1, 0, 1};
static const int DY[8] = {0, 1, 1, 1, 0, -1, -1, -1};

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
