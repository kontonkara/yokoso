//! The toolkit yokoso draws itself with: Wayland surfaces, the GPU, text,
//! input and motion. It knows nothing of bars or Wi-Fi.

pub mod activation;
pub mod app;
pub mod atlas;
pub mod clipboard;
pub mod data_control;
pub mod decode;
pub mod el;
pub mod gamma;
pub mod geometry;
pub mod gpu;
pub mod icons;
pub mod idle;
pub mod image;
pub mod input;
pub mod lock;
pub mod motion;
pub mod paint;
pub mod picture;
pub mod resample;
pub mod scale;
pub mod text;
pub mod theme;

pub use geometry::{Color, Rect};

pub use smithay_client_toolkit::reexports::calloop;
