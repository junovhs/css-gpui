mod backdrop;
mod gradient;
mod mask;
mod scene;
mod shadow;

pub use backdrop::{
    Backdrop, Rect, composite_panel, composite_surface, rounded_coverage, surface_scanlines,
};

pub(crate) use gradient::solid_mix;
pub use gradient::{Gradient, layers, rgba};

pub use mask::LuminanceMask;
pub use scene::{Background, ImagePixels, background_image_urls, blur_radius, stamp};

pub use shadow::{BoxShadow, ShadowMask};
