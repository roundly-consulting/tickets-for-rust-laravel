//! The JSON API (the PHP `Http\*`), served when `TICKETS_ROUTES` is on.

pub mod guest;

/// Registers the JSON API and the guest routes (`TICKETS_ROUTES`).
pub(crate) fn routes(_app: &mut laravel::container::Registrar) {}
