# Choosing noise and chance for a process

Import from `atlas_generation_v2::chance` in a V2 process, or `atlas_chance::chance` in another Rust consumer. Give the process a named stream from its product seed. Keep distances, correlation lengths and sample footprints in the same planar units. Use a field written by another process to supply the guide, observations, intensity or weights. A sampler supplies variation. The process still owns the geographic cause and its response.

| What the process has | What to use | What the draw controls |
|---|---|---|
| A continuous scalar potential | `Gradient` | A smooth field and its analytic slope. Rotate the slope with `curl()` for a divergence-free velocity. |
| Broad relief with finer detail | `Fractal` | Coarse spacing in metres, frequency ratio, Hurst exponent and octave count. Choose signed fBm, turbulence or ridges. |
| Several upstream datasets at different resolutions | `FieldInputs`, `Field` | Bind named sources in map coordinates. A derived slope, sampled raster, constant or generator output can occupy the same input. |
| Escape boundaries shaped by N inputs | `PolynomialFractal` | Each complex coefficient in a monic polynomial has independent real and imaginary field inputs. |
| A branching attractor or a winding parametric path | `AffineSystem`, `Lissajous` | Iterate weighted affine contractions, or trace two harmonic oscillators with field-controlled frequencies and phases. |
| Intermittent positive quantities such as rainfall | `LognormalCascade` | A coarse random excess persists into its descendants. Upstream datasets control the mean and the variation added at each scale. |
| A particular spatial frequency spectrum | `PowerSpectrum` | Gaussian white, pink, brown, blue, violet or a continuous power-law exponent on a periodic tile. |
| Noise recurring over a sequence of rounds or frames | `FreeNoise` | Shuffle and reuse complete source frames using a context length and stride. |
| Cells, boundaries, or a stable site identity | `Cellular` | A jittered site per square, exact nearest and second Euclidean distances, and the winning site's position and ID. |
| A rock fabric, wind direction or wave field | `Gabor::window` | Each upstream bearing, wavelength and amplitude orients a local wave packet. Adjacent packets interfere. |
| Values at scattered points | `GaussianSpectrum::draw` | A correlated field that takes exact observations or, with measurement error, samples their posterior uncertainty. |
| Known pixels, a hole and an exemplar | `PatchPrior`, `PatchPyramid` | New structure sampled from overlapping patches while every known pixel remains fixed. Use the pyramid when the gap exceeds the local patch size. |
| A resource or hazard intensity over ground | `Chance::poisson_points` | Both count and position vary. Intensity is events per square map unit. `Scatter::spaced` serves explicit minimum separation. |
| An item of a catalogue for a place, people or district | `Chance::item`, `Chance::items`, `Chance::item_order` | The item weighs itself for the inputs through its catalogue's `Weighed` implementation ([ADR 0027](adr/0027-catalogue-contract.md)). One item, up to N distinct items, or every item that weighs anything, in drawn order. Each item draws under its own id, so adding an item leaves the others' relative odds and order unchanged. Zero weight excludes an item; nothing weighing gives none. |
| Competing sites, claims, or actions with weights | `Chance::weighted_sample` | A weighted order without replacement. Supply stable IDs and nonnegative weights. Zero weight excludes an item. |
| Two connected endpoints | `Chance::brownian_bridge` | Random transverse displacement, with midpoint standard deviation in metres. Finer subdivisions retain the coarser vertices. |
| A growing fault, ridge or street with a preferred direction | `Walker::step`, `Walker::fork` | Score reachable turns with a caller-supplied ground function and seeded drift. Fork at the current position with an angular offset. The process decides when to branch. |
| A level fluctuating over irregular time steps | `Draws::mean_reverting` | Exact Ornstein–Uhlenbeck transition given mean, long-run deviation, elapsed time and correlation time. |
| Movement through connected ground | `Front::arrivals`, `seep`, `Walker` | Arrival times through resistance, local exchange, or a persistent heading. |

## Wiring datasets into a generator

A `Field` supplies one scalar at a physical point. Give each raster its own origin, sample spacing and edge behavior. Bilinear interpolation puts datasets of different resolutions in the same coordinate frame. The origin is the centre of the first sample. Vector fields use one scalar field per component. `FieldInputs::get` resolves names when wiring the generator. Cloned handles share storage. Weighted sums, products, derivatives and displacement return fields that can feed the next generator.

For example, supply temperature and moisture as standardized rasters, and elevation in metres. Here the caller chooses what these quantities mean. The library handles alignment, derivatives, scale subdivision and sampling.

```rust
use atlas_chance::chance::{Chance, Field, FieldInputs, LognormalCascade};

fn rainfall<'a>(datasets: &FieldInputs<'a>, seed: Chance) -> Result<Field<'a>, String> {
    let mean = Field::weighted(1.0, [(0.4, datasets.get("moisture")?)]);
    let slope = datasets.get("elevation")?.derivative(0, 100.0)?;
    let fine = Field::weighted(0.25, [(0.10, datasets.get("temperature")?), (0.15, slope)]);
    LognormalCascade::field(seed, [0.; 2], 6400.0, mean,
        [0.20.into(), 0.20.into(), fine.clone(), fine])
        .map_err(String::from)
}
```

Choose a nonnegative mean for a precipitation intensity. Each dyadic level multiplies its parent's density by `exp(sZ − s²/2)`, with a standard normal draw keyed to the cell and level. The library samples that level's loading field `s` at the cell centre. The multiplier has expected value one for fixed external guides. Neighbours inherit the draws of their shared ancestors. Finite dyadic levels leave square cell edges visible. This is a positive intensity prior. Separate processes can decide occurrence and transport. [Multiscale lognormal rain rates](https://web.mit.edu/dennism/www/Publications/M33_2001_Gorenburg_etal_AWR.pdf)

## Mathematical fractals and curves

- **Polynomial dynamics.** For degree d, supply d pairs of fields in ascending order, starting with the constant. At physical point p the recurrence is `z ← zᵈ + Σ aₖ(p) zᵏ`. Each coefficient may itself combine N sources. `sampler()` takes p and a separate complex coordinate, reusing its coefficient buffer over many points. Julia mode starts at the complex coordinate. Parameter mode starts at zero and adds that coordinate to the constant term. With degree two and zero supplied coefficients this gives the Mandelbrot escape test. A spatially varying polynomial samples a different local dynamical system at each p. Its output is a conditioned escape-time field. The sampler reports the first iterate beyond a proven escape radius, or `None` after the specified budget. `escape_field` exposes that result as a scalar input for another generator.
- **Affine iterated function systems.** Supply any finite collection of maps `x ← Aᵢx + bᵢ`. Each matrix must have largest singular value less than one. Resolve translations and sampling weights from the datasets at an anchor, then draw a branch at each step. Translations change the attractor's geometry. Changing positive weights changes its sampled density. A zero weight removes the branch. The gallery builds a Barnsley fern with four maps. [Hutchinson, Fractals and Self Similarity](https://maths-people.anu.edu.au/~john/Assets/Research%20Papers/fractals_self-similarity.pdf)
- **Lissajous curves.** Each axis follows `A sin(2πft + φ)`. All six controls can come from upstream fields. Evaluate them at an anchor to get a parametric curve. Rational frequency ratios yield closed paths. These are smooth curves, useful when a caller needs a trajectory.

## Spectral colour and temporal reuse

`PowerSpectrum(β)` samples conjugate Fourier coefficients with expected per-mode power proportional to `|f|⁻ᵝ`, where physical sample spacing determines radial frequency. A separable inverse FFT yields a real periodic tile. White has β = 0 and independent Gaussian values at grid points. Pink has β = 1, brown 2, blue −1 and violet −2. At fixed seed and dimensions the modes keep their phases when β changes. The zero mode takes the lowest spatial frequency's power, so an individual tile can have a nonzero mean. The normalization gives unit ensemble variance. `field()` makes a tile directly usable as a repeating spatial input. Interpolation affects the spectrum between its grid points. ComfyUI's custom sampler accepts a noise provider, and Sonar's power-noise extension illustrates this kind of spectral shaping. [ComfyUI sampler](https://github.com/Comfy-Org/ComfyUI/blob/master/comfy_extras/nodes_custom_sampler.py) · [Sonar power noise](https://github.com/blepping/ComfyUI-sonar/blob/main/docs/advanced_power_noise.md)

`FreeNoise::new(seed, frames, context, stride)` builds a temporal schedule. Each new block shuffles the stride-sized block one context length behind it. A partial final block takes a prefix of that shuffle. `frames(&bank)` yields references to the original whole frames, preserving channels and spatial structure. This implements the paper's noise-rescheduling component. Temporal attention and denoising belong to its video model. The Rust library runs on CPU and WASM. [FreeNoise paper](https://arxiv.org/abs/2310.15169) · [Diffusers shuffle-context implementation](https://github.com/huggingface/diffusers/blob/main/src/diffusers/pipelines/free_noise_utils.py)

## Pointwise fields

`Gradient` uses seeded unit gradient vectors, quintic interpolation and its derivative. The lattice spacing is a characteristic length. `curl()` gives `[∂f/∂y, −∂f/∂x]`. Its divergence vanishes by equality of the mixed partials. `Fractal` rotates and translates each octave independently. For frequency ratio λ and Hurst exponent H, the amplitude ratio is λ⁻ᴴ. At a nonzero sampling footprint the field rolls off octave spacings between two and four pixel spans. This rolls off amplitude, including the positive baseline of turbulence and ridges. Use it for detail on top of a process-owned mean. Nonlinear transforms still have spectral tails. Use a zero footprint for point evaluation. [Perlin's improved-noise construction](https://mrl.cs.nyu.edu/~perlin/noise/)

`Cellular` reports F₁ and F₂ using one jittered point in every square. The 5 × 5 search covers both nearest sites even at a cell corner. F₂ − F₁ delineates their shared boundaries and has units of length. [Worley's cellular basis](https://cedric.cnam.fr/~cubaud/PROCEDURAL/worley.pdf)

`Gabor` draws Poisson impulses on an absolute coordinate grid. Each impulse supplies a cosine inside a Gaussian envelope, smoothly tapered to zero at three standard deviations. The normalization uses the untapered kernel energy, giving approximate unit RMS under a constant unit-amplitude guide. Specify direction in radians **normal to the visible bands**. The guide is evaluated at impulse locations, including the window halo. Supply the same upstream guide in neighbouring windows for a continuous field. Reuse a prepared window for many samples. [Lagae et al., sparse Gabor convolution](https://graphics.cs.kuleuven.be/publications/LLDD09PNSGC/)

```rust
use atlas_chance::chance::{Chance, Gabor, GaborControl};
use atlas_map::Bounds;

let seed = Chance::for_seed(42, "rock.strata");
let fabric = Gabor::window(seed, Bounds(0., 0., 400., 300.), 18., 0.003,
    |[x, _]| GaborControl {
        bearing: 0.6 * (x / 90.).sin(),  // a process can read local strike here
        wavelength: 12.,
        amplitude: 1.,
    })?;
let striation = fabric.sample([120., 80.]).unwrap();
```

## Conditioning on measured values

Choose two correlation lengths and a bearing for an anisotropic squared-exponential Gaussian prior. The sampler draws Fourier frequencies once for the spectrum. For M frequencies its actual covariance is the mean of `cos(ω·(x−y))` over the M modes. Keep the spectrum fixed and change the realization seed to sample multiple outcomes under the same model. The finite approximation has rank at most 2M and can have incidental correlations over long distances. [Rahimi and Recht, random Fourier features](https://papers.neurips.cc/paper_files/paper/2007/hash/013a006f03dbc5392effeb8f18fda755-Abstract.html)

For observations y at X with error covariance R, the pathwise update adds `K(x,X) (K(X,X)+R)⁻¹ (y−f(X)−ε)` to a prior draw f, with an independent ε drawn from the observation errors. The covariance in the correction matches the realized finite spectrum. A small dense Cholesky solve prepares each draw. For N observations setup costs O(MN² + N³) and O(N² + M) storage. Each subsequent point costs O(M). Coincident or numerically dependent hard constraints return an error. Use this for sparse observations. [Wilson et al., pathwise conditioning](https://www.jmlr.org/papers/v22/20-1260.html)

```rust
use atlas_chance::chance::{Chance, GaussianSpectrum, Observation};

// Authored ground is 600 m with 100 m of prior standard deviation.
// A 750 m surveyed height with 10 m error becomes (1.5, 0.1).
let basis = Chance::named(713, "uplift.spectrum");
let model = GaussianSpectrum::new(basis, [15_000., 4_000.], 0.4, 128)?;
let pin = Observation { point: [1000., 250.], value: 1.5, deviation: 0.1 };
let realization = model.draw(Chance::named(42, "uplift.draw"), &[pin])?;
let height_metres = 600. + 100. * realization.sample([3000., 500.]);
```

## Conditioning on a raster or example

`PatchPrior::from_exemplar` takes a finite row-major scalar raster, its width, square patch side and sampling stride. Its equal-weight mixture places a Gaussian around each example patch. At noise level σ the patch score is `(weighted_mean_example − current_patch) / σ²`, using probabilities proportional to `exp(−squared_distance / (2σ²))`. Overlapping patch scores give the gradient of the sum of patch log densities divided by patch area. Annealed Langevin steps sample free pixels with boundary-aware mobility. Fixed pixels stay fixed. The finite schedule yields approximate samples. There is no neural inference, downloaded checkpoint, or training service. [Gaussian-mixture patch diffusion](https://doi.org/10.1007/s10851-024-01180-3) and [Song and Ermon, annealed Langevin sampling](https://proceedings.neurips.cc/paper/2019/hash/3001ef257407d5a371a96dcd947c7d93-Abstract.html)

`PatchPyramid` learns a coarse signal plus the residual between each finer signal and its expanded coarse approximation. This implementation uses 2 × 2 area averages and bilinear expansion. At inference a coarse observation is hard only when every underlying pixel is known. Each finer residual is conditioned on the observed value minus its sampled coarse prediction. The original mask is reinstated on reconstruction. Three levels with a five-pixel patch give a coarsest patch covering twenty original pixels per side. This hierarchy models local multiscale texture. Long connected rivers or ridges still need the process's own geometry. [Burt and Adelson, the Laplacian pyramid](https://cs.nyu.edu/~fergus/teaching/comp_photo/readings/BurtAdelson1983-LaplacianPyramid.pdf)

Use an exemplar with comparable scale and units to the target. Supply a decreasing list of positive σ in the raster's value units, or standardize both rasters by the same exemplar mean and standard deviation. A free pixel is `None`. Zero is a valid fixed value. Sampling work per level scales with target windows × dictionary patches × patch area × sweeps. Exemplar stride reduces dictionary size. Use this method on selected windows and inspect several rolls.

## Probability models

`Chance::stream(feature_id)` gives an independent local sequence for a variable-length algorithm. Draws stay attached to their feature when another feature changes its workload. `weighted_sample` uses the log-space Gumbel top-k race. `poisson_points` thins a homogeneous process under a caller-supplied intensity envelope valid throughout the rectangle. It costs work proportional to area times the envelope. Disjoint windows can use their own stable IDs and bounds. Changing the rectangle changes that window's realization. [Kool et al., Gumbel top-k](https://proceedings.mlr.press/v97/kool19a.html) and [Lewis and Shedler, Poisson thinning](https://onlinelibrary.wiley.com/doi/abs/10.1002/nav.3800260304)

For a mean-reverting level, the previous deviation is multiplied by `exp(−dt/τ)`. The independent Gaussian innovation has deviation `σ √(1−exp(−2dt/τ))`. A Brownian bridge instead fixes both ends of a segment and draws conditional Gaussian midpoints. The variance at each subdivision halves. These are different contracts for time evolution and for a course constrained by two positions.

## Profiles: shaping a line by its organisation across scales

`atlas_chance::profile` shapes lines, such as coasts, by what they show at each physical length. It does not use one roughness setting for every length. A domain process owns the meaning of each profile. The module holds the generic mathematics.

- **`ScaleCurve`.** A figure given at a few lengths in metres and read at any length, linear in log length and constant beyond its ends. Every scale-dependent figure in a character is one of these. A world reads the curve at its long lengths and a refined region at its short ones, so one profile shows each scale its own organisation.
- **`Realization`.** One feature's own draw of its character. Each named trait is log-normal about one: `exp(spread · (√c·z₀ + √(1−c)·zₙ))`, with a shared factor z₀ and the trait's own draw zₙ. Two traits with couplings c₁ and c₂ correlate by √(c₁c₂). The traits scale roughness amplitude and the rates of inlets, capes and detached bodies.
- **`Character`.** The figures for shaping a line, each read at the length it applies to:
  - **Roughness**, per wavelength: swing amplitude as a share of wavelength, cusp sharpening, skew, patchiness, stretch along a grain bearing, and facets: how far the line's runs are drawn along a few fixed bearings from the grain.
  - **Inlets and capes**, per mouth width: the share of line opened by mouths of that octave, length over width with its log spread, taper, axis wander, lean away from the parent line, and pull toward the grain.
  - **Detached bodies**, per body length: clusters per body length of line, members per cluster, offset and spread in body lengths, elongation, and alignment to the line or the grain.

  `Character::mix` blends two characters figure by figure at every length.
- **`shape`.** Shapes courses, open or closed, that keep land on their left, within one band `[finest, coarsest]`. Below `coarsest` a given line carries only its sampling, the corners of a growth grid or the kinks of a parent's polyline, so first it settles each line along its length over a sixth of `coarsest`. A loop too short for that settles over a third of its radius, and no point moves past half its distance to another line. Then, each octave, from the broadest:
  1. It draws each run of line as long as the octave along the two facet bearings that bracket the run's direction, where the character has facets. The corner goes on the side the run already bends to, so facets of broader octaves stand and each octave splits them again. Runs that double back round an inlet's head are left alone.
  2. It cuts inlets and capes of that width.
  3. It sets bodies of that length apart on the right. Bodies come only from the given lines and gather by cluster, not by spawning one another. Each member stands off its own stretch of the line, turned from the line's run over its length, so a cluster follows a curving shore.
  4. It swings every line by one octave of a field shared across stretches.

  Detail finer than an octave lands on the flanks and bodies an octave made, so inlets nest. Each proposal is tested where it is made. It must not cross a line, come closer than its own half-width to one, or swallow one. A swing that would cross is halved, then withheld, over a wavelength about the crossing. The ends of an open course stay fixed, and lengths above the band keep their course, so a refinement adds only finer detail. Stretches of one course take different characters and blend over a stated length, and each may name the bearing its grain runs along. A stretch's draws are keyed by its feature, so changing one stretch's character leaves the rest of the line as it was. Fences are fixed lines nothing may cross, with the allowed side on their left: a region's edge, or a coast that must not change.

The descriptors in `profile::describe` measure real and shaped lines the same way, per ruler length. They give Richardson dimension, persistence, inlets and capes by mouth width with depth over mouth, nesting, alignment harmonics and detached-body statistics. `scripts/coast-teachers.py` prepares real teacher coastlines and the `coast_descriptors` example measures them. The `shape_forms` example of atlas-generation-v2 builds synthetic teachers for forms no earthly line shows from their causes (`teach`), shapes every form of the coast and rim catalogues into gallery panels (`gallery`), fits each form's inlet, cape, roughness and body curves to its teachers (`fit`), and times re-shaping one coast reach (`reroll`). [Shape profiles](shape-profiles.md) describes the workflow. `scripts/coast-gallery.py` plots shores and descriptors into `.artifacts/coast-gallery/`.

## Run the comparisons

The gallery includes a three-raster cubic Julia example. It removes each input in turn and measures which points change escape classification at the same iteration budget. A second sheet shows a classical Mandelbrot slice, an affine fern, a harmonic curve, measured spectra and the source-frame sequence reused by FreeNoise.

```sh
cargo +stable test -p atlas-chance -p atlas-generation-v2
make science
scripts/science fields
scripts/science dynamics
scripts/science conditioning
scripts/science conditioning --terrain path/to/terrain.tif --reference 288 136 --exemplar 152 136
```

The lab uses the native wheel for spatial fields and conditioning. The dynamics command runs the standalone Rust tutorial on fixed inputs. Rasterio reads two disjoint 40 × 40 windows of band 1 from a local terrain export for the conditioning comparison. The example reveals 36 point heights to the Gaussian sampler and only the side portions of the reference to the patch sampler. The two draws share their constraints and colour scale. The default uses a constructed folded band without a database or map generation. PNGs go in `.artifacts/noise-lab/out/`.
