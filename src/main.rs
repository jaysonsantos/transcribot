use std::env::var;

use camino::Utf8PathBuf;
use clap::Parser;
use color_eyre::Result;
use lazy_static::lazy_static;
use teloxide::prelude::*;
use tracing::{error, info};

mod telegram;
mod transcribe;
mod utils;

const BUFFER_SIZE: usize = 65_536;

lazy_static! {
    static ref ARGS: Args = Args::parse();
    static ref WHISPER_PATH: Utf8PathBuf = var("WHISPER_PATH")
        .map(Utf8PathBuf::from)
        .unwrap_or_else(|_| ARGS.whisper_path.clone());
    static ref WHISPER_MODEL: Utf8PathBuf = {
        let model = var("WHISPER_MODEL").unwrap_or_else(|_| ARGS.whisper_model.to_string());
        WHISPER_PATH.join("models").join(model)
    };
}

#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
struct Args {
    #[arg(short('p'), long, env)]
    whisper_path: Utf8PathBuf,
    #[arg(short('m'), long, default_value = r#"ggml-large.bin".into()"#, env)]
    whisper_model: Utf8PathBuf,
    #[arg(short, long, env)]
    telegram_token: String,
}

#[tokio::main]
async fn main() -> Result<()> {
    utils::pre_flight()?;
    let args = &*ARGS;

    let bot = Bot::new(args.telegram_token.clone());
    let me = bot.get_me().await?;
    info!(?me, "Starting with");

    teloxide::repl(bot, |bot: Bot, msg: Message| async move {
        if let Err(err) = telegram::deal_with_message(&bot, &msg).await {
            error!(?err, "Something went wrong");
            bot.send_message(msg.chat.id, format!("Something went wrong: \n{err:?}"))
                .await?;
        }
        Ok(())
    })
    .await;
    Ok(())
}
