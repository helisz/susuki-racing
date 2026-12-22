// One bank shared by the browser, macOS app and gameplay capture.
pub const MASTER_GAIN: f32 = 0.315; // -10 dB across desktop, browser and capture
pub const MUSIC_GAIN: f32 = 0.62 * MASTER_GAIN;
pub const EFFECTS_GAIN: f32 = 0.25 * MASTER_GAIN;
pub const MUSIC: &[u8] = include_bytes!("audio/Digital Empire.mp3");
macro_rules! bank {
    ($($name:literal),+)=>{ &[$(($name,include_bytes!(concat!("audio/",$name,".wav")) as &[u8])),+] };
}
pub const SOUNDS: &[(&str, &[u8])] = bank!(
    "jab", "cross", "palm", "kick", "grab", "parry", "block", "slam", "fall", "sweep", "dash",
    "swish", "disc"
);
