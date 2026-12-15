// Hot loops for the mountain prototype: DLA growth, priority-flood fill + D8 receivers, flow accumulation.
#include <stdlib.h>
#include <math.h>
#include <stdint.h>

static uint64_t rng_s = 88172645463325252ULL;
static inline uint64_t xrand(void) { rng_s ^= rng_s << 13; rng_s ^= rng_s >> 7; rng_s ^= rng_s << 17; return rng_s; }
static inline double urand(void) { return (xrand() >> 11) * (1.0 / 9007199254740992.0); }

static const int DX[8] = {1, 1, 0, -1, -1, -1, 0, 1};
static const int DY[8] = {0, 1, 1, 1, 0, -1, -1, -1};

/* Diffusion-limited aggregation on an n x n grid.
   stickp[i]    probability a walker adjacent to the cluster sticks at cell i (drapes growth onto high ground)
   spawn_cdf[i] cumulative spawn distribution over cells
   parent[i]    out: -2 empty, -1 root, else cell index it attached to
   order[k]     out: k-th occupied cell
   returns number of occupied cells */
int dla(int n, const double *stickp, const double *spawn_cdf, int nseeds, const int *seeds,
        int nparticles, int max_steps, uint64_t seed, int *parent, int *order) {
    rng_s = seed ? seed : 88172645463325252ULL;
    int N = n * n, count = 0, stuck = 0;
    long attempts = 0;
    for (int i = 0; i < N; i++) parent[i] = -2;
    for (int s = 0; s < nseeds; s++) { parent[seeds[s]] = -1; order[count++] = seeds[s]; }
    while (stuck < nparticles && attempts < (long)nparticles * 60) {
        attempts++;
        double r = urand();
        int lo = 0, hi = N - 1;
        while (lo < hi) { int mid = (lo + hi) >> 1; if (spawn_cdf[mid] < r) lo = mid + 1; else hi = mid; }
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
            if (xx < 0 || yy < 0 || xx >= n || yy >= n) break;  /* walked off: discard */
            if (parent[yy * n + xx] != -2) continue;
            x = xx; y = yy;
        }
    }
    return count;
}

/* ---- binary min-heap for priority flood ---- */
typedef struct { double v; int i; } HN;
static void hpush(HN *h, int *sz, double v, int i) {
    int k = (*sz)++;
    h[k].v = v; h[k].i = i;
    while (k > 0) {
        int p = (k - 1) >> 1;
        if (h[p].v <= h[k].v) break;
        HN t = h[p]; h[p] = h[k]; h[k] = t; k = p;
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
        HN t = h[m]; h[m] = h[k]; h[k] = t; k = m;
    }
    return top;
}

/* Priority-flood depression filling (Barnes 2014, epsilon variant) then steepest-descent receivers.
   H rows x W cols. Map edges are outlets. recv[i] = -1 at outlets. rdist[i] = 1 or sqrt2. */
void priority_flood(int H, int W, const double *h, double eps, double *filled, int *recv, double *rdist) {
    int N = H * W, sz = 0;
    HN *heap = (HN *)malloc(sizeof(HN) * (size_t)N);
    char *seen = (char *)calloc((size_t)N, 1);
    int *fp = (int *)malloc(sizeof(int) * (size_t)N);
    for (int y = 0; y < H; y++)
        for (int x = 0; x < W; x++)
            if (y == 0 || x == 0 || y == H - 1 || x == W - 1) {
                int i = y * W + x;
                filled[i] = h[i]; seen[i] = 1; fp[i] = -1;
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
            if (y == 0 || x == 0 || y == H - 1 || x == W - 1) { recv[i] = -1; rdist[i] = 1.0; continue; }
            double best = 0.0; int bj = -1; double bd = 1.0;
            for (int d = 0; d < 8; d++) {
                int j = (y + DY[d]) * W + (x + DX[d]);
                double dist = (d & 1) ? 1.41421356 : 1.0;
                double s = (filled[i] - filled[j]) / dist;
                if (s > best) { best = s; bj = j; bd = dist; }
            }
            if (bj < 0) { bj = fp[i]; bd = 1.0; }
            recv[i] = bj; rdist[i] = bd;
        }
    free(heap); free(seen); free(fp);
}

/* order_desc: cell indices sorted by filled elevation, highest first. A preinitialised (cell area). */
void accumulate(int N, const long *order_desc, const int *recv, double *A) {
    for (int k = 0; k < N; k++) {
        int i = (int)order_desc[k];
        int r = recv[i];
        if (r >= 0) A[r] += A[i];
    }
}
