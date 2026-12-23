//! Layout of the speech library 1.13.8 (sherpa-onnx-c-api.dll). Made from its header by lab/gen_ffi.py.
#![allow(dead_code)]
use std::ffi::{c_char, c_float, c_int};
pub type Str = *const c_char;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FeatureConfig {
    pub sample_rate: c_int,
    pub feature_dim: c_int,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineTransducerModelConfig {
    pub encoder: Str,
    pub decoder: Str,
    pub joiner: Str,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineParaformerModelConfig {
    pub model: Str,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineNemoEncDecCtcModelConfig {
    pub model: Str,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineWhisperModelConfig {
    pub encoder: Str,
    pub decoder: Str,
    pub language: Str,
    pub task: Str,
    pub tail_paddings: c_int,
    pub enable_token_timestamps: c_int,
    pub enable_segment_timestamps: c_int,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineTdnnModelConfig {
    pub model: Str,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineSenseVoiceModelConfig {
    pub model: Str,
    pub language: Str,
    pub use_itn: c_int,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineMoonshineModelConfig {
    pub preprocessor: Str,
    pub encoder: Str,
    pub uncached_decoder: Str,
    pub cached_decoder: Str,
    pub merged_decoder: Str,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineFireRedAsrModelConfig {
    pub encoder: Str,
    pub decoder: Str,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineDolphinModelConfig {
    pub model: Str,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineZipformerCtcModelConfig {
    pub model: Str,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineCanaryModelConfig {
    pub encoder: Str,
    pub decoder: Str,
    pub src_lang: Str,
    pub tgt_lang: Str,
    pub use_pnc: c_int,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineWenetCtcModelConfig {
    pub model: Str,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineOmnilingualAsrCtcModelConfig {
    pub model: Str,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineMedAsrCtcModelConfig {
    pub model: Str,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineFunASRNanoModelConfig {
    pub encoder_adaptor: Str,
    pub llm: Str,
    pub embedding: Str,
    pub tokenizer: Str,
    pub system_prompt: Str,
    pub user_prompt: Str,
    pub max_new_tokens: c_int,
    pub temperature: c_float,
    pub top_p: c_float,
    pub seed: c_int,
    pub language: Str,
    pub itn: c_int,
    pub hotwords: Str,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineFireRedAsrCtcModelConfig {
    pub model: Str,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineQwen3ASRModelConfig {
    pub conv_frontend: Str,
    pub encoder: Str,
    pub decoder: Str,
    pub tokenizer: Str,
    pub max_total_len: c_int,
    pub max_new_tokens: c_int,
    pub temperature: c_float,
    pub top_p: c_float,
    pub seed: c_int,
    pub hotwords: Str,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineCohereTranscribeModelConfig {
    pub encoder: Str,
    pub decoder: Str,
    pub language: Str,
    pub use_punct: c_int,
    pub use_itn: c_int,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineModelConfig {
    pub transducer: OfflineTransducerModelConfig,
    pub paraformer: OfflineParaformerModelConfig,
    pub nemo_ctc: OfflineNemoEncDecCtcModelConfig,
    pub whisper: OfflineWhisperModelConfig,
    pub tdnn: OfflineTdnnModelConfig,
    pub tokens: Str,
    pub num_threads: c_int,
    pub debug: c_int,
    pub provider: Str,
    pub model_type: Str,
    pub modeling_unit: Str,
    pub bpe_vocab: Str,
    pub telespeech_ctc: Str,
    pub sense_voice: OfflineSenseVoiceModelConfig,
    pub moonshine: OfflineMoonshineModelConfig,
    pub fire_red_asr: OfflineFireRedAsrModelConfig,
    pub dolphin: OfflineDolphinModelConfig,
    pub zipformer_ctc: OfflineZipformerCtcModelConfig,
    pub canary: OfflineCanaryModelConfig,
    pub wenet_ctc: OfflineWenetCtcModelConfig,
    pub omnilingual: OfflineOmnilingualAsrCtcModelConfig,
    pub medasr: OfflineMedAsrCtcModelConfig,
    pub funasr_nano: OfflineFunASRNanoModelConfig,
    pub fire_red_asr_ctc: OfflineFireRedAsrCtcModelConfig,
    pub qwen3_asr: OfflineQwen3ASRModelConfig,
    pub cohere_transcribe: OfflineCohereTranscribeModelConfig,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineLMConfig {
    pub model: Str,
    pub scale: c_float,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HomophoneReplacerConfig {
    pub dict_dir: Str,
    pub lexicon: Str,
    pub rule_fsts: Str,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineRecognizerConfig {
    pub feat_config: FeatureConfig,
    pub model_config: OfflineModelConfig,
    pub lm_config: OfflineLMConfig,
    pub decoding_method: Str,
    pub max_active_paths: c_int,
    pub hotwords_file: Str,
    pub hotwords_score: c_float,
    pub rule_fsts: Str,
    pub rule_fars: Str,
    pub blank_penalty: c_float,
    pub hr: HomophoneReplacerConfig,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineRecognizerResult {
    pub text: Str,
    pub timestamps: *const c_float,
    pub count: c_int,
    pub tokens: Str,
    pub tokens_arr: *const Str,
    pub json: Str,
    pub lang: Str,
    pub emotion: Str,
    pub event: Str,
    pub durations: *const c_float,
    pub ys_log_probs: *const c_float,
    pub segment_timestamps: *const c_float,
    pub segment_durations: *const c_float,
    pub segment_texts: Str,
    pub segment_texts_arr: *const Str,
    pub segment_count: c_int,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SileroVadModelConfig {
    pub model: Str,
    pub threshold: c_float,
    pub min_silence_duration: c_float,
    pub min_speech_duration: c_float,
    pub window_size: c_int,
    pub max_speech_duration: c_float,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct TenVadModelConfig {
    pub model: Str,
    pub threshold: c_float,
    pub min_silence_duration: c_float,
    pub min_speech_duration: c_float,
    pub window_size: c_int,
    pub max_speech_duration: c_float,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct VadModelConfig {
    pub silero_vad: SileroVadModelConfig,
    pub sample_rate: c_int,
    pub num_threads: c_int,
    pub provider: Str,
    pub debug: c_int,
    pub ten_vad: TenVadModelConfig,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SpeakerEmbeddingExtractorConfig {
    pub model: Str,
    pub num_threads: c_int,
    pub debug: c_int,
    pub provider: Str,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineTtsVitsModelConfig {
    pub model: Str,
    pub lexicon: Str,
    pub tokens: Str,
    pub data_dir: Str,
    pub noise_scale: c_float,
    pub noise_scale_w: c_float,
    pub length_scale: c_float,
    pub dict_dir: Str,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineTtsMatchaModelConfig {
    pub acoustic_model: Str,
    pub vocoder: Str,
    pub lexicon: Str,
    pub tokens: Str,
    pub data_dir: Str,
    pub noise_scale: c_float,
    pub length_scale: c_float,
    pub dict_dir: Str,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineTtsKokoroModelConfig {
    pub model: Str,
    pub voices: Str,
    pub tokens: Str,
    pub data_dir: Str,
    pub length_scale: c_float,
    pub dict_dir: Str,
    pub lexicon: Str,
    pub lang: Str,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineTtsKittenModelConfig {
    pub model: Str,
    pub voices: Str,
    pub tokens: Str,
    pub data_dir: Str,
    pub length_scale: c_float,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineTtsZipvoiceModelConfig {
    pub tokens: Str,
    pub encoder: Str,
    pub decoder: Str,
    pub vocoder: Str,
    pub data_dir: Str,
    pub lexicon: Str,
    pub feat_scale: c_float,
    pub t_shift: c_float,
    pub target_rms: c_float,
    pub guidance_scale: c_float,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineTtsPocketModelConfig {
    pub lm_flow: Str,
    pub lm_main: Str,
    pub encoder: Str,
    pub decoder: Str,
    pub text_conditioner: Str,
    pub vocab_json: Str,
    pub token_scores_json: Str,
    pub voice_embedding_cache_capacity: c_int,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineTtsSupertonicModelConfig {
    pub duration_predictor: Str,
    pub text_encoder: Str,
    pub vector_estimator: Str,
    pub vocoder: Str,
    pub tts_json: Str,
    pub unicode_indexer: Str,
    pub voice_style: Str,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineTtsModelConfig {
    pub vits: OfflineTtsVitsModelConfig,
    pub num_threads: c_int,
    pub debug: c_int,
    pub provider: Str,
    pub matcha: OfflineTtsMatchaModelConfig,
    pub kokoro: OfflineTtsKokoroModelConfig,
    pub kitten: OfflineTtsKittenModelConfig,
    pub zipvoice: OfflineTtsZipvoiceModelConfig,
    pub pocket: OfflineTtsPocketModelConfig,
    pub supertonic: OfflineTtsSupertonicModelConfig,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineTtsConfig {
    pub model: OfflineTtsModelConfig,
    pub rule_fsts: Str,
    pub max_num_sentences: c_int,
    pub rule_fars: Str,
    pub silence_scale: c_float,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GeneratedAudio {
    pub samples: *const c_float,
    pub n: c_int,
    pub sample_rate: c_int,
}

pub enum Asr {}
pub enum Stream {}
pub enum Vad {}
pub enum Ex {}
pub enum OnStream {}
pub enum Tts {}

#[link(name = "sherpa-onnx-c-api", kind = "raw-dylib")]
unsafe extern "C" {
    pub fn SherpaOnnxCreateOfflineRecognizer(c: *const OfflineRecognizerConfig) -> *const Asr;
    pub fn SherpaOnnxDestroyOfflineRecognizer(p: *const Asr);
    pub fn SherpaOnnxCreateOfflineStream(p: *const Asr) -> *const Stream;
    pub fn SherpaOnnxDestroyOfflineStream(s: *const Stream);
    pub fn SherpaOnnxAcceptWaveformOffline(s: *const Stream, rate: c_int, a: *const c_float, n: c_int);
    pub fn SherpaOnnxDecodeOfflineStream(p: *const Asr, s: *const Stream);
    pub fn SherpaOnnxGetOfflineStreamResult(s: *const Stream) -> *const OfflineRecognizerResult;
    pub fn SherpaOnnxDestroyOfflineRecognizerResult(r: *const OfflineRecognizerResult);

    pub fn SherpaOnnxCreateVoiceActivityDetector(c: *const VadModelConfig, seconds: c_float) -> *const Vad;
    pub fn SherpaOnnxDestroyVoiceActivityDetector(p: *const Vad);
    pub fn SherpaOnnxVoiceActivityDetectorAcceptWaveform(p: *const Vad, a: *const c_float, n: c_int);
    pub fn SherpaOnnxVoiceActivityDetectorEmpty(p: *const Vad) -> c_int;
    pub fn SherpaOnnxVoiceActivityDetectorDetected(p: *const Vad) -> c_int;
    pub fn SherpaOnnxVoiceActivityDetectorPop(p: *const Vad);
    pub fn SherpaOnnxVoiceActivityDetectorClear(p: *const Vad);
    pub fn SherpaOnnxVoiceActivityDetectorReset(p: *const Vad);

    pub fn SherpaOnnxCreateSpeakerEmbeddingExtractor(c: *const SpeakerEmbeddingExtractorConfig) -> *const Ex;
    pub fn SherpaOnnxDestroySpeakerEmbeddingExtractor(p: *const Ex);
    pub fn SherpaOnnxSpeakerEmbeddingExtractorDim(p: *const Ex) -> c_int;
    pub fn SherpaOnnxSpeakerEmbeddingExtractorCreateStream(p: *const Ex) -> *const OnStream;
    pub fn SherpaOnnxSpeakerEmbeddingExtractorIsReady(p: *const Ex, s: *const OnStream) -> c_int;
    pub fn SherpaOnnxSpeakerEmbeddingExtractorComputeEmbedding(p: *const Ex, s: *const OnStream) -> *const c_float;
    pub fn SherpaOnnxSpeakerEmbeddingExtractorDestroyEmbedding(v: *const c_float);
    pub fn SherpaOnnxOnlineStreamAcceptWaveform(s: *const OnStream, rate: c_int, a: *const c_float, n: c_int);
    pub fn SherpaOnnxOnlineStreamInputFinished(s: *const OnStream);
    pub fn SherpaOnnxDestroyOnlineStream(s: *const OnStream);

    pub fn SherpaOnnxCreateOfflineTts(c: *const OfflineTtsConfig) -> *const Tts;
    pub fn SherpaOnnxDestroyOfflineTts(p: *const Tts);
    pub fn SherpaOnnxOfflineTtsSampleRate(p: *const Tts) -> c_int;
    pub fn SherpaOnnxOfflineTtsGenerate(p: *const Tts, text: Str, who: c_int, speed: c_float) -> *const GeneratedAudio;
    pub fn SherpaOnnxDestroyOfflineTtsGeneratedAudio(a: *const GeneratedAudio);
}
