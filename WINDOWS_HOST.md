# cuda-oxide на Windows-хосте: сборка и подключение к своему проекту

Этот форк уже содержит все Windows-патчи (ветка отличается от NVlabs/cuda-oxide):

- `crates/rustc-codegen-cuda/.win-shim/ffi.lib` + `build.rs` — заглушка для `ffi.lib`,
  которую rustc-dev тянет из метаданных `librustc_llvm`, а MSVC-дистрибутив не поставляет;
- `cargo-oxide` собирает бэкенд на Windows всегда в `--release` (debug-линковка dylib
  упирается в лимит MSVC link.exe LNK1189 «65535 objects»); имена `.so` заменены на
  платформенные `DLL_PREFIX/DLL_SUFFIX`;
- `cuda-bindings/build.rs` знает `CUDA_PATH` и `lib\x64`;
- `cuda-core` — касты `as u32` там, где bindgen на MSVC генерит C-enum'ы как `i32`;
- `oxide-artifacts` пишет COFF (эмбеддинг device-кода в exe);
- `libnvvm-sys`/`nvjitlink-sys` находят `nvvm64_40_0.dll` и `nvJitLink_130_0.dll`
  (в CUDA 13.x лежат в `nvvm\bin\x64` и `bin\x64`).

**stress_gpu не нужен** — это внешний полигон. Достаточно этого репозитория.

---

## 1. Требования к машине (один раз)

| Компонент | Зачем |
|---|---|
| Visual Studio 2022 / Build Tools (MSVC x64 + Windows SDK) | link.exe для хост-кода и backend-dll |
| CUDA Toolkit 13.x (инсталлятор сам ставит `CUDA_PATH`) | заголовки, `cuda.lib`, NVVM/nvJitLink |
| Драйвер NVIDIA | `nvcuda.dll`, исполнение на GPU |
| rustup + git | тулчейн подтянется сам по `rust-toolchain.toml` |
| `pip install libclang` | libclang.dll для bindgen — без установки LLVM |

Переменные окружения для bindgen (один раз, пути подставить под свои версии MSVC/SDK):

```cmd
setx LIBCLANG_PATH "C:\Users\<you>\AppData\Local\Programs\Python\Python312\Lib\site-packages\clang\native"
setx BINDGEN_EXTRA_CLANG_ARGS "-isystem\"D:\Program Files\Microsoft Visual Studio\2022\Community\VC\Tools\MSVC\14.44.35207\include\" -isystem\"C:\Program Files (x86)\Windows Kits\10\Include\10.0.26100.0\ucrt\" -isystem\"C:\Program Files (x86)\Windows Kits\10\Include\10.0.26100.0\um\" -isystem\"C:\Program Files (x86)\Windows Kits\10\Include\10.0.26100.0\shared\""
```

`LIBCLANG_PATH` — каталог с `libclang.dll` из pip-пакета. `BINDGEN_EXTRA_CLANG_ARGS`
нужен потому, что clang вне vcvars-окружения не находит `stdlib.h` (ucrt/MSVC include).

## 2. Забрать репозиторий и собрать тулинг

```bash
git clone <этот-форк> cuda-oxide
cd cuda-oxide

# 2.1 Бэкенд-плагин rustc (release обязателен; rustup сам скачает
#     nightly из rust-toolchain.toml + rust-src/rustc-dev/llvm-tools)
cd crates/rustc-codegen-cuda
cargo build --release
# артефакт: target/release/rustc_codegen_cuda.dll
cd ../..

# 2.2 CLI-оркестратор
cargo install --path crates/cargo-oxide     # -> ~/.cargo/bin/cargo-oxide.exe
```

## 3. Смоук-тест (проверяет весь конвейер + GPU)

```bash
cargo oxide run vecadd        # из корня репо; ожидаемо: "SUCCESS: All 1024 elements correct!"
```

Прошёл — значит работают: загрузка backend-dll в rustc, llc из rustup-sysroot,
COFF-эмбеддинг device-кода, линковка Driver API, исполнение на GPU.

## 4. Подключение к своему проекту

Структура (репозиторий — submodule или просто папка, где угодно):

```
myapp/
├── vendor/cuda-oxide/       # этот форк целиком
├── .cargo/cuda-oxide.toml
├── rust-toolchain.toml
├── Cargo.toml
└── src/main.rs
```

`Cargo.toml` — только три path-dep, остальное дерево подтянется само и
статически влинкуется в exe:

```toml
[dependencies]
cuda-core   = { path = "vendor/cuda-oxide/crates/cuda-core" }
cuda-device = { path = "vendor/cuda-oxide/crates/cuda-device" }
cuda-host   = { path = "vendor/cuda-oxide/crates/cuda-host" }
```

`rust-toolchain.toml` — **точная копия** из корня форка. Backend-dll слинкована
против `rustc_driver` конкретного nightly; другой rustc её не загрузит:

```toml
[toolchain]
channel = "nightly-2026-04-03"
components = ["rust-src", "rustc-dev", "rust-analyzer", "clippy", "llvm-tools"]
```

`.cargo/cuda-oxide.toml` — пин бэкенда (автосборку cargo-oxide включает только
когда `crates/rustc-codegen-cuda` находится ВВЕРХ по дереву от CWD, а `vendor/`
лежит вбок, поэтому путь задаётся явно):

```toml
backend = "vendor/cuda-oxide/crates/rustc-codegen-cuda/target/release/rustc_codegen_cuda.dll"
```

Альтернатива конфигу — переменная `CUDA_OXIDE_BACKEND=<путь к dll>`.

Ядра пишутся прямо в приложении (образцы: `crates/rustc-codegen-cuda/examples/*`,
минимальный — `vecadd`):

```rust
use cuda_device::{DisjointSlice, cuda_module, kernel, thread};

#[cuda_module]
mod kernels {
    use super::*;

    #[kernel]
    pub fn vecadd(a: &[f32], b: &[f32], mut c: DisjointSlice<f32>) {
        let idx = thread::index_1d();
        let idx_raw = idx.get();
        if let Some(c_elem) = c.get_mut(idx) {
            *c_elem = a[idx_raw] + b[idx_raw];
        }
    }
}
```

Сборка всего приложения одной командой (никогда не голым `cargo build` —
device-код без бэкенда не скомпилируется):

```bash
cargo oxide build --arch sm_120     # или cargo oxide run
```

## 5. Деплой на другие машины

Exe самодостаточен, кроме:

- **драйвер NVIDIA** — единственное системное требование;
- `nvvm64_40_0.dll` + `nvJitLink_130_0.dll` — положить рядом с exe
  (из `CUDA_PATH\nvvm\bin\x64` и `CUDA_PATH\bin\x64`; входят в redistributable-список
  CUDA). Нужны LTOIR-пути в рантайме; на машине с установленным Toolkit
  найдутся и без копирования.

## 6. Известные грабли

- `LNK1181: cannot open input file 'ffi.lib'` — сборка бэкенда идёт в обход
  `build.rs` (например, чужой RUSTFLAGS перекрыл link-search). Убедитесь, что
  `.win-shim/ffi.lib` на месте.
- `LNK1189: library limit of 65535 objects` — бэкенд собрали в debug. На Windows
  только `--release` (cargo-oxide делает это сам).
- `fatal error: 'stdlib.h' file not found` при bindgen — не задан/устарел
  `BINDGEN_EXTRA_CLANG_ARGS` (пути зависят от версии MSVC/SDK).
- Разовые падения rustc `STATUS_HEAP_CORRUPTION` на nightly — флаки, повторите сборку.
- Обновили тулчейн → пересоберите backend-dll и переустановите cargo-oxide.
