mod app;
mod dashboard;
mod link;
mod live;
mod ring;
mod store;
mod turn;

fn main() -> anyhow::Result<()> {
    app::run()
}

#[cfg(test)]
mod tests;
