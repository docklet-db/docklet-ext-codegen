use std::collections::BTreeSet;
use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Request {
    #[serde(default)]
    dialect: String,
    #[serde(default)]
    schema: Option<String>,
    #[serde(default)]
    table: Option<String>,
    #[serde(default)]
    options: Value,
    #[serde(default)]
    data: Value,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ColumnInfo {
    name: String,
    data_type: String,
    #[serde(default = "default_true")]
    nullable: bool,
    #[serde(default)]
    primary_key: bool,
    #[serde(default)]
    comment: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum ExtView {
    Code {
        label: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        language: Option<String>,
        text: String,
    },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExtExport {
    label: String,
    file_name: String,
    ext: String,
    content: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Response {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    subtitle: Option<String>,
    views: Vec<ExtView>,
    exports: Vec<ExtExport>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SemanticType {
    Bool,
    Int32,
    Int64,
    Float,
    Decimal,
    Date,
    DateTime,
    Time,
    Uuid,
    Json,
    Bytes,
    String,
}

fn parse_precision_scale(dt: &str) -> (Option<u32>, Option<u32>) {
    let Some(open) = dt.find('(') else { return (None, None); };
    let Some(close) = dt[open + 1..].find(')') else { return (None, None); };
    let inner = &dt[open + 1..open + 1 + close];
    let mut parts = inner.split(',').map(|s| s.trim().split_whitespace().next().unwrap_or(""));
    let p = parts.next().and_then(|s| s.parse::<u32>().ok());
    let sc = parts.next().and_then(|s| s.parse::<u32>().ok());
    (p, sc)
}

fn classify_type(data_type: &str) -> SemanticType {
    let raw = data_type.trim();
    let up = raw.to_uppercase();
    let base = up.split('(').next().unwrap_or(&up).trim();
    let (p, s) = parse_precision_scale(&up);

    if base == "BOOL" || base == "BOOLEAN" || base == "BIT" || up.starts_with("TINYINT(1)") || (base == "NUMBER" && p == Some(1) && s.unwrap_or(0) == 0) {
        return SemanticType::Bool;
    }
    if base.contains("JSON") {
        return SemanticType::Json;
    }
    if base == "UUID" || base == "UNIQUEIDENTIFIER" {
        return SemanticType::Uuid;
    }
    if base.contains("BLOB") || base == "BYTEA" || base == "RAW" || base.contains("BINARY") || base == "IMAGE" {
        return SemanticType::Bytes;
    }
    if base.contains("TIMESTAMP") || base.contains("DATETIME") {
        return SemanticType::DateTime;
    }
    if base == "DATE" {
        return SemanticType::Date;
    }
    if base == "TIME" || base.starts_with("TIME ") {
        return SemanticType::Time;
    }
    if base == "DECIMAL" || base == "NUMERIC" || base == "MONEY" || base == "SMALLMONEY" {
        return SemanticType::Decimal;
    }
    if base == "NUMBER" {
        if let Some(scale) = s {
            if scale > 0 {
                return SemanticType::Decimal;
            }
        }
        return match p {
            Some(prec) if prec <= 9 => SemanticType::Int32,
            Some(prec) if prec <= 18 => SemanticType::Int64,
            Some(_) => SemanticType::Decimal,
            None => SemanticType::Decimal,
        };
    }
    if base.contains("DOUBLE") || base.contains("FLOAT") || base == "REAL" || base == "BINARY_FLOAT" || base == "BINARY_DOUBLE" {
        return SemanticType::Float;
    }
    if base.contains("BIGINT") || base == "INT8" || base == "BIGSERIAL" {
        return SemanticType::Int64;
    }
    if base == "INT" || base == "INTEGER" || base == "INT4" || base == "INT2" || base == "SMALLINT" || base == "TINYINT" || base == "MEDIUMINT" || base == "SERIAL" || base == "SMALLSERIAL" {
        return SemanticType::Int32;
    }
    SemanticType::String
}

fn split_words(raw: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = raw.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_alphanumeric() {
            if !cur.is_empty() {
                words.push(cur.to_lowercase());
                cur.clear();
            }
            continue;
        }
        if c.is_uppercase() && !cur.is_empty() {
            let prev = chars[i - 1];
            let next_lower = chars.get(i + 1).is_some_and(|n| n.is_lowercase());
            if prev.is_lowercase() || (prev.is_uppercase() && next_lower) {
                words.push(cur.to_lowercase());
                cur.clear();
            }
        }
        cur.push(c);
    }
    if !cur.is_empty() {
        words.push(cur.to_lowercase());
    }
    words
}

fn to_pascal(raw: &str, strip_table_prefix: bool) -> String {
    let mut words = split_words(raw);
    if strip_table_prefix && words.len() > 1 && matches!(words[0].as_str(), "t" | "tb" | "tbl") {
        words.remove(0);
    }
    if words.is_empty() {
        return "Entity".into();
    }
    let mut out = String::new();
    for w in words {
        let mut cs = w.chars();
        if let Some(first) = cs.next() {
            out.extend(first.to_uppercase());
            out.push_str(cs.as_str());
        }
    }
    if out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        out.insert(0, 'M');
    }
    out
}

fn to_camel(raw: &str) -> String {
    let words = split_words(raw);
    if words.is_empty() {
        return "field".into();
    }
    let mut out = words[0].clone();
    for w in &words[1..] {
        let mut cs = w.chars();
        if let Some(first) = cs.next() {
            out.extend(first.to_uppercase());
            out.push_str(cs.as_str());
        }
    }
    if out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    out
}

fn to_snake(raw: &str) -> String {
    let words = split_words(raw);
    if words.is_empty() {
        return "field".into();
    }
    let mut out = words.join("_");
    if out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    out
}

fn sanitize_comment(c: &str) -> String {
    c.replace("*/", "* /").replace('\r', " ").replace('\n', " ").trim().to_string()
}

fn escape_java_ident(name: &str) -> String {
    const KW: &[&str] = &[
        "abstract", "assert", "boolean", "break", "byte", "case", "catch", "char", "class", "const", "continue",
        "default", "do", "double", "else", "enum", "extends", "final", "finally", "float", "for", "goto", "if",
        "implements", "import", "instanceof", "int", "interface", "long", "native", "new", "package", "private",
        "protected", "public", "return", "short", "static", "strictfp", "super", "switch", "synchronized", "this",
        "throw", "throws", "transient", "try", "void", "volatile", "while", "record",
    ];
    if KW.contains(&name) { format!("{name}Value") } else { name.to_string() }
}

fn escape_rust_ident(name: &str) -> String {
    const KW: &[&str] = &[
        "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn", "for", "if", "impl",
        "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "self", "Self", "static",
        "struct", "super", "trait", "true", "type", "unsafe", "use", "where", "while", "async", "await", "dyn",
    ];
    if KW.contains(&name) { format!("r#{name}") } else { name.to_string() }
}

fn escape_python_ident(name: &str) -> String {
    const KW: &[&str] = &[
        "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class", "continue", "def",
        "del", "elif", "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda",
        "nonlocal", "not", "or", "pass", "raise", "return", "try", "while", "with", "yield", "type",
    ];
    if KW.contains(&name) { format!("{name}_") } else { name.to_string() }
}

fn gen_java(table: &str, table_comment: Option<&str>, cols: &[ColumnInfo], jpa: bool, camel: bool, comments: bool) -> (String, String) {
    let class_name = to_pascal(table, true);
    let mut imports = BTreeSet::new();
    imports.insert("lombok.Data".to_string());
    if jpa {
        imports.insert("jakarta.persistence.*".to_string());
    } else {
        imports.insert("com.baomidou.mybatisplus.annotation.TableField".to_string());
        imports.insert("com.baomidou.mybatisplus.annotation.TableId".to_string());
        imports.insert("com.baomidou.mybatisplus.annotation.TableName".to_string());
    }

    let mut fields = String::new();
    for col in cols {
        let sem = classify_type(&col.data_type);
        let jtype = match sem {
            SemanticType::Bool => "Boolean",
            SemanticType::Int32 => "Integer",
            SemanticType::Int64 => "Long",
            SemanticType::Float => "Double",
            SemanticType::Decimal => {
                imports.insert("java.math.BigDecimal".to_string());
                "BigDecimal"
            }
            SemanticType::Date => {
                imports.insert("java.time.LocalDate".to_string());
                "LocalDate"
            }
            SemanticType::DateTime => {
                imports.insert("java.time.LocalDateTime".to_string());
                "LocalDateTime"
            }
            SemanticType::Time => {
                imports.insert("java.time.LocalTime".to_string());
                "LocalTime"
            }
            SemanticType::Bytes => "byte[]",
            SemanticType::Uuid | SemanticType::Json | SemanticType::String => "String",
        };
        let raw_name = if camel { to_camel(&col.name) } else { col.name.to_lowercase() };
        let fname = escape_java_ident(&raw_name);

        if comments {
            if let Some(c) = col.comment.as_deref().map(sanitize_comment).filter(|s| !s.is_empty()) {
                fields.push_str(&format!("    /** {c} */\n"));
            }
        }
        if jpa {
            if col.primary_key {
                fields.push_str("    @Id\n");
            }
            let nullable_attr = if !col.nullable && !col.primary_key { ", nullable = false" } else { "" };
            fields.push_str(&format!("    @Column(name = \"{}\"{nullable_attr})\n", col.name));
        } else if col.primary_key {
            fields.push_str(&format!("    @TableId(\"{}\")\n", col.name));
        } else {
            fields.push_str(&format!("    @TableField(\"{}\")\n", col.name));
        }
        fields.push_str(&format!("    private {jtype} {fname};\n\n"));
    }

    let mut out = String::new();
    for imp in imports {
        out.push_str(&format!("import {imp};\n"));
    }
    out.push('\n');
    if comments {
        if let Some(tc) = table_comment.map(sanitize_comment).filter(|s| !s.is_empty()) {
            out.push_str(&format!("/**\n * {tc}\n */\n"));
        }
    }
    out.push_str("@Data\n");
    if jpa {
        out.push_str(&format!("@Entity\n@Table(name = \"{table}\")\n"));
    } else {
        out.push_str(&format!("@TableName(\"{table}\")\n"));
    }
    out.push_str(&format!("public class {class_name} {{\n\n{}}}\n", fields.trim_end()));
    (out, format!("{class_name}.java"))
}

fn gen_typescript(table: &str, table_comment: Option<&str>, cols: &[ColumnInfo], zod: bool, camel: bool, comments: bool) -> (String, String) {
    let type_name = to_pascal(table, true);
    let schema_name = format!("{type_name}Schema");
    let mut out = String::new();
    if zod {
        out.push_str("import { z } from \"zod\";\n\n");
    }
    if comments {
        if let Some(tc) = table_comment.map(sanitize_comment).filter(|s| !s.is_empty()) {
            out.push_str(&format!("/** {tc} */\n"));
        }
    }

    if zod {
        out.push_str(&format!("export const {schema_name} = z.object({{\n"));
        for col in cols {
            let sem = classify_type(&col.data_type);
            let mut ztype = match sem {
                SemanticType::Bool => "z.boolean()",
                SemanticType::Int32 | SemanticType::Int64 => "z.number().int()",
                SemanticType::Float | SemanticType::Decimal => "z.number()",
                SemanticType::Uuid => "z.string().uuid()",
                SemanticType::Json => "z.record(z.string(), z.unknown())",
                SemanticType::Bytes => "z.instanceof(Uint8Array)",
                SemanticType::Date | SemanticType::DateTime | SemanticType::Time | SemanticType::String => "z.string()",
            }
            .to_string();
            if col.nullable && !col.primary_key {
                ztype.push_str(".nullable()");
            }
            let fname = if camel { to_camel(&col.name) } else { col.name.clone() };
            if comments {
                if let Some(c) = col.comment.as_deref().map(sanitize_comment).filter(|s| !s.is_empty()) {
                    out.push_str(&format!("  /** {c} */\n"));
                }
            }
            out.push_str(&format!("  {fname}: {ztype},\n"));
        }
        out.push_str("});\n\n");
        out.push_str(&format!("export type {type_name} = z.infer<typeof {schema_name}>;\n"));
    } else {
        out.push_str(&format!("export interface {type_name} {{\n"));
        for col in cols {
            let sem = classify_type(&col.data_type);
            let base = match sem {
                SemanticType::Bool => "boolean",
                SemanticType::Int32 | SemanticType::Int64 | SemanticType::Float | SemanticType::Decimal => "number",
                SemanticType::Json => "Record<string, unknown>",
                SemanticType::Bytes => "Uint8Array",
                SemanticType::Date | SemanticType::DateTime | SemanticType::Time | SemanticType::Uuid | SemanticType::String => "string",
            };
            let t = if col.nullable && !col.primary_key { format!("{base} | null") } else { base.to_string() };
            let fname = if camel { to_camel(&col.name) } else { col.name.clone() };
            if comments {
                if let Some(c) = col.comment.as_deref().map(sanitize_comment).filter(|s| !s.is_empty()) {
                    out.push_str(&format!("  /** {c} */\n"));
                }
            }
            out.push_str(&format!("  {fname}: {t};\n"));
        }
        out.push_str("}\n");
    }

    (out, format!("{}.ts", to_camel(&type_name)))
}

fn gen_go(table: &str, table_comment: Option<&str>, cols: &[ColumnInfo], camel: bool, comments: bool) -> (String, String) {
    let struct_name = to_pascal(table, true);
    let mut needs_time = false;
    let mut needs_json = false;
    let mut body = String::new();

    for col in cols {
        let sem = classify_type(&col.data_type);
        let base = match sem {
            SemanticType::Bool => "bool",
            SemanticType::Int32 => "int32",
            SemanticType::Int64 => "int64",
            SemanticType::Float | SemanticType::Decimal => "float64",
            SemanticType::Date | SemanticType::DateTime | SemanticType::Time => {
                needs_time = true;
                "time.Time"
            }
            SemanticType::Json => {
                needs_json = true;
                "json.RawMessage"
            }
            SemanticType::Bytes => "[]byte",
            SemanticType::Uuid | SemanticType::String => "string",
        };
        let go_type = if col.nullable && !col.primary_key && base != "[]byte" && base != "json.RawMessage" {
            format!("*{base}")
        } else {
            base.to_string()
        };
        let field_name = to_pascal(&col.name, false);
        let json_name = if camel { to_camel(&col.name) } else { to_snake(&col.name) };
        let omitempty = if col.nullable && !col.primary_key { ",omitempty" } else { "" };
        let comment_tail = if comments {
            col.comment
                .as_deref()
                .map(sanitize_comment)
                .filter(|s| !s.is_empty())
                .map(|c| format!(" // {c}"))
                .unwrap_or_default()
        } else {
            String::new()
        };
        body.push_str(&format!(
            "\t{field_name} {go_type} `json:\"{json_name}{omitempty}\" db:\"{}\"`{comment_tail}\n",
            col.name
        ));
    }

    let mut out = String::from("package model\n\n");
    if needs_time || needs_json {
        out.push_str("import (\n");
        if needs_json {
            out.push_str("\t\"encoding/json\"\n");
        }
        if needs_time {
            out.push_str("\t\"time\"\n");
        }
        out.push_str(")\n\n");
    }
    if comments {
        if let Some(tc) = table_comment.map(sanitize_comment).filter(|s| !s.is_empty()) {
            out.push_str(&format!("// {struct_name} {tc}\n"));
        }
    }
    out.push_str(&format!("type {struct_name} struct {{\n{body}}}\n\n"));
    out.push_str(&format!("func ({struct_name}) TableName() string {{\n\treturn \"{table}\"\n}}\n"));
    (out, format!("{}.go", to_snake(&struct_name)))
}

fn gen_rust(table: &str, table_comment: Option<&str>, cols: &[ColumnInfo], camel: bool, comments: bool) -> (String, String) {
    let struct_name = to_pascal(table, true);
    let mut out = String::from("use serde::{Deserialize, Serialize};\n\n");
    if comments {
        if let Some(tc) = table_comment.map(sanitize_comment).filter(|s| !s.is_empty()) {
            out.push_str(&format!("/// {tc}\n"));
        }
    }
    out.push_str("#[derive(Debug, Clone, Serialize, Deserialize)]\n");
    if camel {
        out.push_str("#[serde(rename_all = \"camelCase\")]\n");
    }
    out.push_str(&format!("pub struct {struct_name} {{\n"));
    for col in cols {
        let sem = classify_type(&col.data_type);
        let base = match sem {
            SemanticType::Bool => "bool",
            SemanticType::Int32 => "i32",
            SemanticType::Int64 => "i64",
            SemanticType::Float | SemanticType::Decimal => "f64",
            SemanticType::Json => "serde_json::Value",
            SemanticType::Bytes => "Vec<u8>",
            SemanticType::Date | SemanticType::DateTime | SemanticType::Time | SemanticType::Uuid | SemanticType::String => "String",
        };
        let rtype = if col.nullable && !col.primary_key { format!("Option<{base}>") } else { base.to_string() };
        let snake = to_snake(&col.name);
        let ident = escape_rust_ident(&snake);
        if comments {
            if let Some(c) = col.comment.as_deref().map(sanitize_comment).filter(|s| !s.is_empty()) {
                out.push_str(&format!("    /// {c}\n"));
            }
        }
        if !camel && snake != col.name {
            out.push_str(&format!("    #[serde(rename = \"{}\")]\n", col.name));
        }
        out.push_str(&format!("    pub {ident}: {rtype},\n"));
    }
    out.push_str("}\n");
    (out, format!("{}.rs", to_snake(&struct_name)))
}

fn gen_python(table: &str, table_comment: Option<&str>, cols: &[ColumnInfo], camel: bool, comments: bool) -> (String, String) {
    let class_name = to_pascal(table, true);
    let mut imports = BTreeSet::new();
    let mut needs_any = false;
    let mut needs_optional = false;
    let mut body = String::new();

    for col in cols {
        let sem = classify_type(&col.data_type);
        let base = match sem {
            SemanticType::Bool => "bool",
            SemanticType::Int32 | SemanticType::Int64 => "int",
            SemanticType::Float => "float",
            SemanticType::Decimal => {
                imports.insert("from decimal import Decimal");
                "Decimal"
            }
            SemanticType::Date => {
                imports.insert("from datetime import date");
                "date"
            }
            SemanticType::DateTime => {
                imports.insert("from datetime import datetime");
                "datetime"
            }
            SemanticType::Time => {
                imports.insert("from datetime import time");
                "time"
            }
            SemanticType::Uuid => {
                imports.insert("from uuid import UUID");
                "UUID"
            }
            SemanticType::Json => {
                needs_any = true;
                "dict[str, Any]"
            }
            SemanticType::Bytes => "bytes",
            SemanticType::String => "str",
        };
        let nullable = col.nullable && !col.primary_key;
        if nullable {
            needs_optional = true;
        }
        let ptype = if nullable { format!("Optional[{base}]") } else { base.to_string() };
        let raw_name = if camel { to_camel(&col.name) } else { to_snake(&col.name) };
        let fname = escape_python_ident(&raw_name);
        let desc = if comments {
            col.comment.as_deref().map(sanitize_comment).filter(|s| !s.is_empty())
        } else {
            None
        };
        let default_expr = match (nullable, desc) {
            (true, Some(c)) => format!(" = Field(default=None, description=\"{}\")", c.replace('"', "\\\"")),
            (true, None) => " = None".into(),
            (false, Some(c)) => format!(" = Field(description=\"{}\")", c.replace('"', "\\\"")),
            (false, None) => String::new(),
        };
        body.push_str(&format!("    {fname}: {ptype}{default_expr}\n"));
    }

    let mut out = String::new();
    if needs_any || needs_optional {
        let mut t = Vec::new();
        if needs_any { t.push("Any"); }
        if needs_optional { t.push("Optional"); }
        out.push_str(&format!("from typing import {}\n", t.join(", ")));
    }
    for imp in imports {
        out.push_str(&format!("{imp}\n"));
    }
    out.push_str("from pydantic import BaseModel, Field\n\n\n");
    out.push_str(&format!("class {class_name}(BaseModel):\n"));
    if comments {
        if let Some(tc) = table_comment.map(sanitize_comment).filter(|s| !s.is_empty()) {
            out.push_str(&format!("    \"\"\"{tc}\"\"\"\n\n"));
        }
    }
    if body.is_empty() {
        out.push_str("    pass\n");
    } else {
        out.push_str(&body);
    }
    (out, format!("{}.py", to_snake(&class_name)))
}

fn handle(req: Request) -> Response {
    let target = req.options.get("target").and_then(Value::as_str).unwrap_or("java-mybatis");
    let camel = req.options.get("camelCase").and_then(Value::as_bool).unwrap_or(true);
    let comments = req.options.get("includeComments").and_then(Value::as_bool).unwrap_or(true);

    let src = req.data.get("sourceTable").unwrap_or(&Value::Null);
    let table = src
        .get("table")
        .and_then(Value::as_str)
        .or(req.table.as_deref())
        .unwrap_or("entity")
        .to_string();
    let schema = src.get("schema").and_then(Value::as_str).or(req.schema.as_deref());
    let dialect = src
        .get("dialect")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(if req.dialect.is_empty() { "sql" } else { &req.dialect });
    let table_comment = src
        .get("details")
        .and_then(|d| d.get("comment"))
        .and_then(Value::as_str);

    let cols: Vec<ColumnInfo> = src
        .get("columns")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();

    if cols.is_empty() {
        return Response {
            ok: false,
            error: Some("未读取到表的列结构，请先打开或刷新该表后重试。".into()),
            title: "实体类代码生成".into(),
            subtitle: None,
            views: vec![],
            exports: vec![],
        };
    }

    let (code, file_name, lang, label) = match target {
        "java-jpa" => {
            let (c, f) = gen_java(&table, table_comment, &cols, true, camel, comments);
            (c, f, "java", "Java (JPA)")
        }
        "typescript" => {
            let (c, f) = gen_typescript(&table, table_comment, &cols, false, camel, comments);
            (c, f, "typescript", "TypeScript")
        }
        "typescript-zod" => {
            let (c, f) = gen_typescript(&table, table_comment, &cols, true, camel, comments);
            (c, f, "typescript", "TypeScript + Zod")
        }
        "go" => {
            let (c, f) = gen_go(&table, table_comment, &cols, camel, comments);
            (c, f, "go", "Go Struct")
        }
        "rust" => {
            let (c, f) = gen_rust(&table, table_comment, &cols, camel, comments);
            (c, f, "rust", "Rust Struct")
        }
        "python-pydantic" => {
            let (c, f) = gen_python(&table, table_comment, &cols, camel, comments);
            (c, f, "python", "Python (Pydantic)")
        }
        _ => {
            let (c, f) = gen_java(&table, table_comment, &cols, false, camel, comments);
            (c, f, "java", "Java (MyBatis-Plus)")
        }
    };

    let ext = file_name.rsplit('.').next().unwrap_or("txt").to_string();
    let scope = match schema {
        Some(s) if !s.is_empty() => format!("{s}.{table}"),
        _ => table.clone(),
    };

    Response {
        ok: true,
        error: None,
        title: format!("{table} · {label}"),
        subtitle: Some(format!("{scope} ({dialect}) · {} 个字段 · {label}", cols.len())),
        views: vec![ExtView::Code {
            label: format!("{label} 源码"),
            language: Some(lang.into()),
            text: code.clone(),
        }],
        exports: vec![ExtExport {
            label: format!("导出 {file_name}…"),
            file_name,
            ext,
            content: code,
        }],
    }
}

fn main() {
    let mut input = String::new();
    if io::stdin().read_to_string(&mut input).is_err() {
        return;
    }
    let resp = match serde_json::from_str::<Request>(&input) {
        Ok(req) => handle(req),
        Err(e) => Response {
            ok: false,
            error: Some(format!("扩展输入 JSON 解析失败：{e}")),
            title: "实体类代码生成".into(),
            subtitle: None,
            views: vec![],
            exports: vec![],
        },
    };
    let _ = serde_json::to_writer(io::stdout().lock(), &resp);
    let _ = io::stdout().write_all(b"\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample_req(target: &str) -> Request {
        serde_json::from_value(json!({
            "dialect": "oracle",
            "schema": "HR",
            "table": "TB_ASSET_ORDERS",
            "options": { "target": target, "camelCase": true, "includeComments": true },
            "data": {
                "sourceTable": {
                    "schema": "HR",
                    "table": "TB_ASSET_ORDERS",
                    "dialect": "oracle",
                    "columns": [
                        { "name": "ORDER_ID", "dataType": "NUMBER(18)", "nullable": false, "primaryKey": true, "comment": "订单主键" },
                        { "name": "TOTAL_AMOUNT", "dataType": "NUMBER(12,2)", "nullable": false, "primaryKey": false, "comment": "总金额" },
                        { "name": "IS_ACTIVE", "dataType": "NUMBER(1)", "nullable": false, "primaryKey": false, "comment": "是否启用" },
                        { "name": "TYPE", "dataType": "VARCHAR2(32)", "nullable": true, "primaryKey": false, "comment": "订单类型" },
                        { "name": "CREATED_AT", "dataType": "TIMESTAMP(6)", "nullable": true, "primaryKey": false, "comment": "创建时间" }
                    ],
                    "details": { "comment": "资产订单主表" }
                }
            }
        }))
        .unwrap()
    }

    #[test]
    fn generates_all_seven_targets_cleanly_with_keyword_safety() {
        for (target, must_contain, ext) in [
            ("java-mybatis", "@TableName(\"TB_ASSET_ORDERS\")", "java"),
            ("java-jpa", "@Entity", "java"),
            ("typescript", "export interface AssetOrders", "ts"),
            ("typescript-zod", "AssetOrdersSchema = z.object", "ts"),
            ("go", "type AssetOrders struct", "go"),
            ("rust", "pub r#type: Option<String>", "rs"),
            ("python-pydantic", "class AssetOrders(BaseModel):", "py"),
        ] {
            let res = handle(sample_req(target));
            assert!(res.ok, "target {target} failed: {:?}", res.error);
            assert_eq!(res.exports[0].ext, ext);
            let ExtView::Code { text, .. } = &res.views[0];
            assert!(text.contains(must_contain), "target {target} missing `{must_contain}`:\n{text}");
            assert!(text.contains("订单主键"), "target {target} missing Chinese comment");
        }
    }

    #[test]
    fn maps_pg_mysql_mssql_sqlite_types_accurately() {
        assert_eq!(classify_type("jsonb"), SemanticType::Json);
        assert_eq!(classify_type("uuid"), SemanticType::Uuid);
        assert_eq!(classify_type("tinyint(1)"), SemanticType::Bool);
        assert_eq!(classify_type("bytea"), SemanticType::Bytes);
        assert_eq!(classify_type("NUMBER(10,2)"), SemanticType::Decimal);
        assert_eq!(classify_type("NUMBER(8)"), SemanticType::Int32);
        assert_eq!(classify_type("BIGINT"), SemanticType::Int64);
        assert_eq!(classify_type("DATETIME2(3)"), SemanticType::DateTime);
        assert_eq!(classify_type("DATETIMEOFFSET"), SemanticType::DateTime);
        assert_eq!(classify_type("UNIQUEIDENTIFIER"), SemanticType::Uuid);
        assert_eq!(classify_type("BIT"), SemanticType::Bool);
        assert_eq!(classify_type("SMALLMONEY"), SemanticType::Decimal);
        assert_eq!(classify_type("NVARCHAR(100)"), SemanticType::String);
        assert_eq!(classify_type("VARBINARY(MAX)"), SemanticType::Bytes);
        assert_eq!(classify_type("IMAGE"), SemanticType::Bytes);
    }
}
