# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

# コミュニケーション
- 日本語で応答する（コード・変数名は英語）
- 簡潔に回答し、自明な説明は省略する
- 複雑なタスクでは実装前に計画を提示し、承認後に着手する

# コードスタイル
- 関数型アプローチを優先し、副作用を最小化する
- ライブラリコードでは`unwrap()`/`panic!`を避け、`Result`で返す
- エラーは握りつぶさず、意味のあるメッセージ付きで処理する

# Git規約
- Conventional Commits形式、本文は日本語（例: `feat: ユーザー認証にOAuth2を追加`）
- 確認なしに自動コミット・自動pushしない

# 禁止事項
- README・ドキュメントを勝手に生成・変更しない
- テストコードを確認なしに削除・コメントアウトしない
- 既存の動作するコードを理由なくリファクタリングしない

# コマンド
```bash
cargo build --release
cargo test --lib                                  # ユニットテスト（単体で完結）
cargo test -p hcxasm --lib test_macro_expansion   # 単一テスト
cargo test -p hcxasm --test integration           # 下記の前提が必要
cargo clippy --all-targets
```
- 統合テストは、このリポジトリの親ディレクトリに`py/test_files/`がある前提（本家hcxasmリポジトリ内に配置する構成）。単独cloneでは5件すべて失敗する
- 統合テストは`target/debug/hcxasm`を直接実行する
- `cargo fmt`は未適用。無関係な整形差分を出さない

# アーキテクチャ
Python版[hcxasm](https://github.com/nasu8151/hcxasm)のRust移植。`hcxasm`（アセンブラ、lib + bin）と`load4e`（HC4E用シリアルローダー）は互いに依存しない。

処理の流れ: `main.rs` → `preprocess()` → `assemble()` → `output::write_*`

- `preprocess()`: コメント除去、`.DEF`の置換、マクロ展開、`.INCLUDE`を処理し、`PrepLine`（処理後の行, 行番号, 元の行, アドレス）を返す
- `assemble()`: 命令を符号化し、`.EQU`をラベルとして登録し、`#LABEL:n`（ラベルアドレスのn番目のニブル）を最後に解決する
- アドレスは両方で別々に数える。リスト出力は両者の一致が前提なので、アドレスに影響する変更は両方に入れる
- `.ORG`は両方で処理し、解析は`parse_org()`を共用する。配置済みアドレスへの書き込みはエラー
- 命令の追加時は、`inst_dict()`（アーキテクチャ別オペコード）と`inst_type()`（オペランド種別、全アーキテクチャ共通）の両方を更新する
- マクロ内からのマクロ呼び出しと、`LABEL: MACRO`形式は展開されない
- バージョンは各`Cargo.toml`と`main.rs`の`#[command(version)]`の両方にある
