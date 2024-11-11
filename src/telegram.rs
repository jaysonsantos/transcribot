use std::{collections::HashSet, sync::Arc};

use teloxide::{
    net::Download,
    prelude::*,
    types::{ChatAction, MessageKind},
    Bot,
};
use tokio::io;
use tracing::{error, info, info_span, instrument, Instrument};

use crate::{transcribe::Transcriber, BUFFER_SIZE};

#[derive(Clone)]
pub struct TelegramBot {
    bot: Bot,
    admin_ids: Arc<HashSet<u64>>,
    transcriber: Transcriber,
}

impl TelegramBot {
    pub fn new(bot: Bot, admin_ids: HashSet<u64>, transcriber: Transcriber) -> Self {
        TelegramBot {
            bot,
            admin_ids: Arc::new(admin_ids),
            transcriber,
        }
    }

    #[instrument(skip_all, fields(chat_id = %msg.chat.id), err)]
    pub async fn deal_with_message(&self, msg: &Message) -> ResponseResult<()> {
        if let Err(err) = self.real_deal_with_message(&msg).await {
            let message = if self.is_message_from_admin(&msg) {
                format!("Something went wrong: {:?}", err)
            } else {
                "Something went wrong".to_string()
            };
            error!(?err, "Something went wrong");
            self.bot.send_message(msg.chat.id, message).await?;
        }
        Ok(())
    }

    #[instrument(skip_all, fields(chat_id = %msg.chat.id), err)]
    async fn real_deal_with_message(&self, msg: &Message) -> color_eyre::Result<()> {
        info!("Processing message {msg:?}");

        let voice = msg.voice().map(|voice| &voice.file.id);
        let video = msg.video().map(|video| &video.file.id);
        let video_note = msg.video_note().map(|video_note| &video_note.file.id);
        let media = msg
            .audio()
            .map(|audio| &audio.file.id)
            .or(voice)
            .or(video)
            .or(video_note);

        let file_id = if let Some(audio) = media {
            audio
        } else {
            if msg.chat.is_group() {
                return Ok(()); // ignore group messages that are not audio
            }
            info!("No audio file found");
            self.bot
                .send_message(msg.chat.id, "Please send me an audio file")
                .reply_to_message_id(msg.id)
                .await?;
            return Ok(());
        };
        self.bot
            .send_chat_action(msg.chat.id, ChatAction::Typing)
            .await?;
        let file = self.bot.get_file(file_id).await?;

        let (reader, writer) = io::duplex(BUFFER_SIZE);

        let lebot = self.bot.clone();
        let download_file_handle = tokio::spawn(async move {
            info!(?file.path, ?file.id, "downloading file");
            let mut writer = writer;
            lebot.download_file(&file.path, &mut writer).await
        })
        .instrument(info_span!("download_file"));

        let text = self.transcriber.transcribe_file(reader).await?;
        download_file_handle.await??;
        self.bot
            .send_message(msg.chat.id, text)
            .reply_to_message_id(msg.id)
            .await?;
        Ok(())
    }

    pub fn is_message_from_admin(&self, message: &Message) -> bool {
        match &message.kind {
            MessageKind::Common(m) => m
                .from
                .as_ref()
                .filter(|u| self.admin_ids.contains(&u.id.0))
                .is_some(),
            _ => false,
        }
    }
}
