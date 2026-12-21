# hcxasm-rs

## もくじ

- [hcxasm-rs](#hcxasm-rs)
  - [もくじ](#もくじ)
  - [概要](#概要)
  - [クイックスタート](#クイックスタート)
  - [CLIリファレンス (hcxasm.py)](#cliリファレンス-hcxasmpy)
  - [アセンブリ記法の要点](#アセンブリ記法の要点)
  - [HC4E ローダー / デバッグ (load4e)](#hc4e-ローダー--デバッグ-load4e)

## 概要

[hcxasm](https://github.com/nasu8151/hcxasm)のうち、CLIアセンブラとHC4<sub>E</sub>用ローダのRust移植版です。

- 対象CPU: HC4 / HC4<sub>E</sub> / HC4XR
- 入力: `.asm`ファイル
- 出力: `binary` / `hex` / `vhex` / `ihex` / `text` / `list`
- 補助機能: HC4E向けシリアルローダー (`load4e.py`)

## クイックスタート

基本実行:

```bash
hcxasm test/sample.asm
```

主な使用例:

```bash
# 出力ファイルを指定
hcxasm test/sample.asm -o sample.bin

# Intel HEXで出力
hcxasm py/test_files/dice4e.asm -a HC4E -f ihex -o dice4e.hex

# リスト出力 (ソース対応付き)
hcxasm test/sample.asm -f list -o sample.lst -v

# .INCLUDE検索パスを追加
hcxasm test/sample.asm -L ./include
```

## CLIリファレンス (hcxasm.py)

```text
hcxasm <input.asm> [options]

Options:
  -o, --output <file>          出力ファイル名
  -a, --architecture <arch>    HC4 | HC4E (default: HC4)
  -f, --format <fmt>           binary | hex | ihex | vhex | text | list
  -v, --verbose                詳細ログを表示
  -q, --quiet                  出力メッセージを抑制
  -L, --include-path <path>    .INCLUDE 検索パスを追加 (複数指定可)
```

## アセンブリ記法の要点

コメント:

- `;` 以降はコメントとして扱われます
- `//` 形式のコメントも利用できます

オペランド:

- `r0` - `r15`: 4bitレジスタ
- `#i`: 即値 (`#12`, `#0xC`, `#0b1100` など)
- `JP` 条件: `C`, `NC`, `Z`, `NZ` など

ラベル指定:

```assembly
loop:
  li #loop:1
  li #loop:0
  jp
```

疑似命令/ディレクティブ:

```assembly
.DEFINE FROM TO
.MACRO NAME ARG1 ARG2 ...
  ; body
.ENDM
.INCLUDE /path/to/file
.EQU NAME VALUE
```

- `.DEFINE`, `.DEF`
  - 引数 : `FROM`, `TO`
  - `FROM`の名前を持つシンボルを作成し、それを`TO`に機械的に置き換えます。C言語の`#define`に近い効果を持ちます。
- `.MACRO`
  - 引数 : `NAME`, `ARG1`, `ARG2`, ...
  - `NAME`の名前を持つマクロを作成し、それ以降のコードにある`NAME`をマクロの中身で置き換えます。
  - また、`ARG1`, `ARG2`, ...はマクロの内部で同じ名前のシンボルとして、マクロ呼び出し時の値に定義され、`.DEFINE`で作成されたシンボルと同様にふるまいます。
  - 必ずマクロ定義の末尾に`.ENDM`, `.ENDMACRO`を置いてください。
- `.ENDM`
  - 引数 : なし
  - マクロ定義を終了します。
  - マクロ外に置いた時の動作は未定義です。
- `.INCLUDE`, `.INC`
  - 引数 : `/path/to/file`
  - `/path/to/file`をアセンブル時に結合します

## HC4E ローダー / デバッグ (load4e)

`load4e` はシリアル経由でHC4Eへロード・レジスタ確認・トレースを行います。

使用例:

```bash
# Intel HEXをロード
load4e load --file dice4e.hex --port COM3 --baudrate 115200

# レジスタ確認
load4e register --port COM3

# JSON形式
load4e --json register --port COM3

# 実行トレース
load4e trace --port COM3
```
