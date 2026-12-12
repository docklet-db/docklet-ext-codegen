# docklet-ext-codegen

[Docklet](https://github.com/SliverKeigo/docklet-app) 的可选 **实体类代码生成（Codegen）** 扩展（纯 Rust 实现，零运行期依赖，单文件 < 500 KB）。预编译发布覆盖 macOS（`arm64` / `x64`）、Linux（`x64`）与 Windows（`x64`）。

## 功能特性

- **7 种常用语言 / 框架一键生成**（表右键 →「生成实体类代码…」或 `⌘P`）：
  - **Java (MyBatis-Plus + Lombok)**（`@Data` / `@TableName` / `@TableId` / `@TableField`）
  - **Java (JPA + Lombok)**（`@Entity` / `@Table` / `@Id` / `@Column`）
  - **TypeScript Interface**
  - **TypeScript + Zod Schema**（校验 Schema + `z.infer` 类型推断）
  - **Go Struct**（含 `json` 与 `db` 结构体标签与可空指针）
  - **Rust Struct**（`serde::Serialize` / `Deserialize` + `Option<T>` + `#[serde(rename)]`）
  - **Python (Pydantic v2)**（`BaseModel` + `Field` 注释与 `Optional[T]`）
- **五方言精确类型映射**：自动识别 Oracle `NUMBER(p,s)` / `VARCHAR2` / `CLOB` / `BLOB`、PostgreSQL `uuid` / `jsonb` / `timestamptz`、MySQL `tinyint(1)` / `decimal` / `datetime`、SQL Server `uniqueidentifier` / `datetime2` / `datetimeoffset` / `bit` / `money` / `smallmoney` / `varbinary(max)` 与 SQLite 列类型，完整保留可空性、主键标注与中文注释。
- **支持一键复制与源码文件导出**：支持开关字段驼峰命名与注释保留，直接导出 `.java` / `.ts` / `.go` / `.rs` / `.py` 文件。

## 安装

在 Docklet 的 **设置 → 扩展** 中找到「实体类代码生成 (Codegen)」点击手动安装即可（永不静默自动下载），或本地构建后选择 **从本地目录安装…**。

## 本地开发与测试

```sh
cargo test
cargo build --release
mkdir -p dist/codegen
cp target/release/docklet-ext-codegen manifest.json dist/codegen/
```

## 发布

同步更新 `Cargo.toml` 与 `manifest.json` 中的 `version`，推送后打 tag `v<version>`。GitHub Actions 会交叉构建四平台安装包并连同 `extension.json` 发布到 Releases。

## License

[MIT](./LICENSE)
