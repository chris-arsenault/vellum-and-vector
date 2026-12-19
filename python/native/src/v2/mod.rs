//! Bindings for the V2 generator, kept only to compare its worlds with Copperhead's.
use pyo3::prelude::*;

pub mod catalogues;
mod drafts;
mod planning;
mod profiles;
mod publication;

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    profiles::register(m)?;
    m.add_class::<drafts::NativeDraft>()
}
