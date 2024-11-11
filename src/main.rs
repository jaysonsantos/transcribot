use std::{collections::HashSet, sync::Arc};

use camino::Utf8PathBuf;
use clap::Parser;
use color_eyre::Result;
use lazy_static::lazy_static;
use teloxide::prelude::*;
use tokio::fs::File;
use tokio::io::BufReader;
use tracing::info;
use transcribe::{whisper::Whisper, Transcriber};

mod telegram;
mod transcribe;
mod utils;

const BUFFER_SIZE: usize = 65_536;

lazy_static! {
    static ref ARGS: Args = Args::parse();
    // static ref WHISPER_PATH: Utf8PathBuf = var("WHISPER_PATH")
    //     .map(Utf8PathBuf::from)
    //     .unwrap_or_else(|_| ARGS.whisper_path.clone());
    // static ref WHISPER_MODEL: Utf8PathBuf = {
    //     let model = var("WHISPER_MODEL").unwrap_or_else(|_| ARGS.whisper_model.to_string());
    //     WHISPER_PATH.join("models").join(model)
    // };
    // static ref ADMINS: HashSet<u64> = {
    //     let mut set = HashSet::new();
    //     for admin_id in &ARGS.telegram_bot_admin_ids {
    //         set.insert(*admin_id);
    //     }

    //     set
    // };
}

#[derive(Parser, Debug)]
struct BotArgs {
    #[arg(short('p'), long, env)]
    whisper_path: Utf8PathBuf,
    #[arg(short('m'), long, default_value = r#"ggml-large.bin".into()"#, env)]
    whisper_model: Utf8PathBuf,
    #[arg(short, long, env)]
    telegram_token: String,
    #[arg(short('a'), long, env)]
    telegram_bot_admin_ids: Vec<u64>,
}

#[derive(Parser, Debug)]
struct TranscribeFile {
    #[arg(short('p'), long, env)]
    whisper_path: Utf8PathBuf,
    #[arg(short('m'), long, default_value = r#"ggml-large.bin".into()"#, env)]
    whisper_model: Utf8PathBuf,
    #[arg(short, long, env)]
    file: Utf8PathBuf,
}

#[derive(Debug, Parser)]
#[command(author, version, about, long_about = None)]
enum Args {
    Bot(BotArgs),
    TranscribeFile(TranscribeFile),
}

#[tokio::main]
async fn main() -> Result<()> {
    utils::pre_flight()?;

    let args = &*ARGS;
    match args {
        Args::Bot(bot) => {
            run_bot(bot).await?;
        }
        Args::TranscribeFile(args) => {
            let model = args.whisper_model.clone();
            let model = if model.exists() {
                model
            } else {
                let whisper_path = args.whisper_path.clone();
                whisper_path.join("models").join(model)
            };

            let transcriber =
                Transcriber::new(Whisper::new(args.whisper_path.clone(), model).await?);
            let f = BufReader::new(File::open(&args.file).await?);
            println!("{:?}", transcriber.transcribe_file(f).await?);
        }
    }
    Ok(())
}

async fn run_bot(args: &BotArgs) -> Result<()> {
    let mut admins = HashSet::new();
    for admin_id in &args.telegram_bot_admin_ids {
        admins.insert(*admin_id);
    }

    let bot = Bot::new(args.telegram_token.clone());
    let me = bot.get_me().await?;
    info!(?me, ?admins, "Starting with");
    let botot = Arc::new(telegram::TelegramBot::new(
        bot.clone(),
        admins,
        Transcriber::new(
            Whisper::new(args.whisper_path.clone(), args.whisper_model.clone()).await?,
        ),
    ));

    let handler = Update::filter_message().endpoint(
        |_bot: Bot, botot: Arc<telegram::TelegramBot>, msg: Message| async move {
            botot.deal_with_message(&msg).await?;
            respond(())
        },
    );
    Dispatcher::builder(bot, handler)
        .dependencies(dptree::deps![botot])
        .enable_ctrlc_handler()
        .build()
        .dispatch()
        .await;
    Ok(())
}
