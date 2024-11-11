mod ffmpeg;
mod process;
pub mod whisper;

use tokio::io::{self, AsyncRead};
use tracing::{info_span, instrument, Instrument};

use crate::BUFFER_SIZE;

#[derive(Debug, Clone)]
pub struct Transcriber {
    whisper: whisper::Whisper,
}

impl Transcriber {
    pub fn new(whisper: whisper::Whisper) -> Self {
        Self { whisper }
    }

    #[instrument(skip_all, err)]
    pub async fn transcribe_file<I>(&self, maybe_encoded_file: I) -> color_eyre::Result<String>
    where
        I: AsyncRead + Unpin,
    {
        let (read_wav, write_wav) = io::duplex(BUFFER_SIZE);

        let decode_handle = ffmpeg::decode_audio(maybe_encoded_file, write_wav)
            .instrument(info_span!("decode_audio"));
        #[cfg(not(feature = "linked-whisper"))]
        let transcribed = self.whisper.subprocess_transcribe(read_wav);
        #[cfg(feature = "linked-whisper")]
        let transcribed = whisper::bindings_transcribe(read_wav)?;

        let (transcribed, decode) = tokio::join!(transcribed, decode_handle);
        let transcribed = transcribed?;
        decode?;

        Ok(transcribed)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use camino::Utf8PathBuf;
    use color_eyre::{eyre::WrapErr, Result};
    use tokio::{fs::File, io, time::sleep};
    use tracing::{info, info_span, Instrument};

    use crate::{
        transcribe::{whisper::Whisper, Transcriber},
        utils::{copy_moved, pre_flight},
        BUFFER_SIZE,
    };

    #[tokio::test]
    async fn cursor() -> Result<()> {
        pre_flight()?;
        let path = Utf8PathBuf::from(".")
            .canonicalize_utf8()?
            .join("fixtures/hello-world.ogg");
        let f = File::open(&path).await.wrap_err(path)?;
        let (reader, writer) = io::duplex(BUFFER_SIZE);

        let transcriber = Transcriber::new(
            Whisper::new(
                Utf8PathBuf::from(".cache"),
                Utf8PathBuf::from(".cache/models/ggml-base.en.bin"),
            )
            .await?,
        );
        let transcribe_handle = transcriber
            .transcribe_file(reader)
            .instrument(info_span!("transcribe_file"));

        info!("copying file");
        let copied_bytes = copy_moved(f, writer);
        let (transcribe_handle, copied_bytes) = tokio::join!(transcribe_handle, copied_bytes);
        let copied_bytes = copied_bytes?;
        info!(?copied_bytes, "copied file");

        let text = transcribe_handle.wrap_err("failed to transcribe file")?;

        sleep(Duration::from_secs(2)).await;
        assert_eq!(text, "\n[00:00:00.000 --> 00:00:02.000]   Hello world\n\n");
        Ok(())
    }
}
