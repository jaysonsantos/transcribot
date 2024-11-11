use std::process::Stdio;

use camino::Utf8PathBuf;
use color_eyre::{eyre::WrapErr, Result};
use tokio::{
    io,
    io::{AsyncRead, AsyncReadExt},
    process::Command,
};
use tracing::{info, instrument};

use crate::{transcribe::process::ensure_exit_ok, utils::copy_moved, BUFFER_SIZE};

#[derive(Debug, Clone)]
pub struct Whisper {
    bin: Utf8PathBuf,
    model: Utf8PathBuf,
}

impl Whisper {
    pub async fn new(path: Utf8PathBuf, model: Utf8PathBuf) -> Result<Self> {
        let bin = path.join("whisper-cpp");
        ensure_whisper(&bin).await?;
        Ok(Self { bin, model })
    }

    #[instrument(skip(wav_file, self), err, ret)]
    pub async fn subprocess_transcribe<I>(&self, wav_file: I) -> Result<String>
    where
        I: AsyncRead + Unpin + Send + 'static,
    {
        let (mut read_output, write_output) = io::duplex(BUFFER_SIZE);

        let bin = &self.bin;
        let args = ["-m", self.model.as_str(), "-l", "auto", "-otxt", "-"];
        let mut child = Command::new(bin)
            .args(&args)
            .stderr(Stdio::piped())
            .stdout(Stdio::piped())
            .stdin(Stdio::piped())
            .spawn()
            .wrap_err_with(|| format!("failed to spawn whisper-cpp {}", bin))?;
        info!("starting whisper-cpp {}", args.join(" "));
        let mut stderr = child.stderr.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let stdin = child.stdin.take().unwrap();

        let input_handle = copy_moved(wav_file, stdin);
        let output_handle = copy_moved(stdout, write_output);

        let (input, output) = tokio::join!(input_handle, output_handle);

        ensure_exit_ok(&mut child, &mut stderr)
            .await
            .wrap_err("whisper-cpp did not work")?;
        input.wrap_err("failed to pipe wav file to whisper-cpp")?;
        let written = output.wrap_err("failed ot read whisper-cpp result")?;
        let mut buffer = Vec::with_capacity(written as usize);

        read_output.read_to_end(&mut buffer).await?;
        Ok(String::from_utf8_lossy(&buffer).to_string())
    }
}

pub async fn ensure_whisper(bin: &Utf8PathBuf) -> Result<()> {
    Command::new(bin)
        .output()
        .await
        .wrap_err_with(|| format!("whisper not found on {bin}"))?;
    Ok(())
}

#[cfg(feature = "linked-whisper")]
pub use self::bindings::bindings_transcribe;

#[cfg(feature = "linked-whisper")]
mod bindings {
    use std::sync::Arc;

    use color_eyre::{
        eyre::{eyre, WrapErr},
        Result,
    };
    use lazy_static::lazy_static;
    use tokio::{
        io,
        io::{AsyncRead, AsyncReadExt},
        spawn,
        sync::Mutex,
        task::spawn_blocking,
    };
    use tracing::{info, instrument};
    use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperState};

    use crate::{BUFFER_SIZE, WHISPER_MODEL};

    fn new_whisper_context() -> Result<WhisperContext> {
        Ok(WhisperContext::new(WHISPER_MODEL.as_str())?)
    }

    fn get_context() -> Result<&'static WhisperContext> {
        lazy_static! {
            static ref WHISPER_CONTEXT: Result<WhisperContext> =
                new_whisper_context().wrap_err("failed to create context");
        }
        match &*WHISPER_CONTEXT {
            Ok(rv) => Ok(rv),
            Err(e) => Err(eyre!("failed to initialize whisper context: {:?}", e)),
        }
    }

    async fn get_context_async() -> Result<&'static WhisperContext> {
        Ok(spawn_blocking(|| get_context()).await??)
    }

    #[instrument(skip(wav_file), err, ret)]
    pub async fn bindings_transcribe<I>(wav_file: I) -> Result<String>
    where
        I: AsyncRead + Unpin + Send + 'static,
    {
        let context = get_context_async().await?;
        let (_read_output, _write_output) = io::duplex(BUFFER_SIZE);
        let state = Arc::new(Mutex::new(context.create_state()?));

        let cloned = state.clone();
        // An early lock so the data feeding is done before checking the segments
        let handle = spawn(async move { feed_state_with_wave(cloned, wav_file).await });
        handle.await??;
        Ok(read_from_state(state).await?)
    }

    async fn read_from_state(state: Arc<Mutex<WhisperState<'static>>>) -> Result<String> {
        let state = state.lock().await;
        let segments = (0..state.full_n_segments()?)
            .map(|segment| state.full_get_segment_text(segment).map_err(Into::into))
            .collect::<Result<Vec<String>>>()?;
        let segments = segments.join("");
        Ok(segments)
    }

    async fn feed_state_with_wave<'a, I>(
        state: Arc<Mutex<WhisperState<'a>>>,
        mut wav_file: I,
    ) -> Result<()>
    where
        I: AsyncRead + Unpin + Send + 'static,
    {
        let mut state = state.lock().await;

        let mut buffer = [0; 8192];
        let params = || {
            let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
            params.set_n_threads(1);
            // and set the language to translate to to english
            params.set_language(Some("en"));
            // we also explicitly disable anything that prints to stdout
            params.set_print_special(false);
            params.set_print_progress(false);
            params.set_print_realtime(false);
            params.set_print_timestamps(false);
            params
        };

        loop {
            let a = wav_file.read(&mut buffer[..]).await;
            let x = vec![];
            match a {
                Ok(0) => break,
                Ok(_n) => {
                    let b = state.full(params(), &x[..])?;
                    info!(?b, "state.full");
                }
                Err(e) => return Err(eyre!("failed to read wav file: {:?}", e)),
            }
        }
        Ok(())
    }
}
