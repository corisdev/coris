fn main() {
    // `coris [folder | file.coris-workspace]`
    coris_ui::run(std::env::args_os().nth(1).map(Into::into));
}
