#[path = "cases/geology.rs"]
mod cases;
#[path = "../../../benches/measure.rs"]
mod measure;

fn main() {
    {
        measure::heading();
        cases::run();
    }
}
