#[cfg(not(target_arch = "wasm32"))]
#[path = "cases/collections.rs"]
mod cases;
#[cfg(not(target_arch = "wasm32"))]
#[path = "../../../benches/measure.rs"]
mod measure;

fn main() {
    #[cfg(not(target_arch = "wasm32"))]
    {
        measure::heading();
        cases::run();
    }
}
