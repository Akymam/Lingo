# Чужие модели и библиотеки · Third-party models and libraries

Тексты лицензий лежат в папке [licenses](licenses). Спасибо всем авторам.

## Модели

| Что | Для чего | Автор | Лицензия |
|---|---|---|---|
| [Gemma 4 12B QAT q4_0](https://huggingface.co/google/gemma-4-12B-it-qat-q4_0-gguf) | перевод | Google DeepMind | Apache 2.0 |
| [Parakeet TDT 0.6B v3](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3), int8 | английская и французская речь | NVIDIA | CC BY 4.0 |
| [Parakeet Ultra](https://huggingface.co/moondream/parakeet-ultra), int8 | второе мнение об английской речи | Moondream, на основе модели NVIDIA | CC BY 4.0 |
| [GigaAM v3](https://github.com/salute-developers/GigaAM), int8 | русская речь | GigaChat Team | MIT |
| [Silero TTS v5](https://github.com/snakers4/silero-models), голос xenia | русский голос | Silero Team | **CC BY-NC-SA 4.0, только некоммерческое использование** |
| [Silero Stress](https://github.com/snakers4/silero-stress) | ударения | Silero Team | MIT |
| [Silero VAD](https://github.com/snakers4/silero-vad) | где в звуке есть речь | Silero Team | MIT |
| [Kokoro 82M](https://huggingface.co/hexgrad/Kokoro-82M) | английский голос | hexgrad | Apache 2.0 |
| [RVC](https://github.com/RVC-Project/Retrieval-based-Voice-Conversion-WebUI) и его [модели](https://huggingface.co/lj1995/VoiceConversionWebUI) (HuBERT, RMVPE) | превращает чистую речь в голос автора | RVC-Project | MIT |
| [CAM++](https://github.com/modelscope/3D-Speaker) | кто говорит | 3D-Speaker | Apache 2.0 |
| [CMUdict](https://github.com/cmusphinx/cmudict) | как читаются английские слова | Carnegie Mellon University | BSD |
| Словарь [vosk-tts](https://github.com/alphacep/vosk-tts) | список русских слов, хранится в виде хешей | Alpha Cephei | Apache 2.0 |

**Что изменено.** Модели Silero переведены из PyTorch в ONNX, из них взят один голос; изменённые файлы распространяются на тех же условиях CC BY-NC-SA 4.0. Модели распознавания речи получены в виде ONNX от проекта sherpa-onnx, при установке они переупаковываются под быстрый запуск. Авторы моделей не связаны с Lingo и не одобряли его.

## Программы и библиотеки

| Что | Автор | Лицензия |
|---|---|---|
| [llama.cpp](https://github.com/ggml-org/llama.cpp) | The ggml authors | MIT |
| [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) | Next-gen Kaldi | Apache 2.0 |
| [eSpeak NG](https://github.com/espeak-ng/espeak-ng), внутри sherpa-onnx, и его данные | eSpeak NG | GPL-3.0 |
| [ONNX Runtime](https://github.com/microsoft/onnxruntime) | Microsoft | MIT |
| DirectML, Visual C++ Runtime | Microsoft | условия Microsoft для распространяемых файлов |
| CUDA Runtime, cuBLAS | NVIDIA | [NVIDIA CUDA EULA](https://docs.nvidia.com/cuda/eula/index.html), распространяемые файлы |
| LLVM OpenMP | LLVM Project | Apache 2.0 с исключением LLVM |
| [Slint](https://slint.dev), окно программы | SixtyFPS GmbH | GPL-3.0 |
| Библиотеки Rust | разные | полный список: [licenses/rust.txt](licenses/rust.txt) |

## Названия

Unreal Engine, Nanite, Lumen, Niagara и MetaHuman это товарные знаки Epic Games. Deadlock, имена его героев, предметов и умений принадлежат Valve. В Lingo есть только сами названия, чтобы правильно их переводить. Epic Games и Valve не связаны с Lingo и не одобряли его.
