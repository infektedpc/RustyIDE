mod app;

fn main() -> cosmic::iced::Result {
    cosmic::app::run::<app::App>(
        cosmic::app::Settings::default().client_decorations(true),
        (),
    )
}
