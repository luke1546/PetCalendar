//! The `--model-test` protocol without the app, for comparing the rules on their own.
fn main() -> std::io::Result<()> {
    petcalendar_core::model_mode::run()
}
