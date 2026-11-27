# T08: 清理 `eucli-run` 残留的 FastWindow 兼容代码（纯通用化）

## 目标
彻底移除 `eucli-run-cli` 源码与测试中残留的两处 FastWindow 历史兼容逻辑，使 `eucli-run` 成为 100% 仓库无关、零业务硬编码的纯通用动作调度器：
1. 移除 `CANDIDATE_MANIFESTS` 中的 `".fast-window-dev-protocol/fast-window-dev-protocol.json"` 自动兜底路径；
2. 移除 `import-legacy` 子命令及对应的旧版 `app-registry.json` 导入逻辑。

## 必须修改的范围（Scope）
仅限以下文件（**严禁修改 `legacy/` 目录**）：
1. `src/manifest.rs`
2. `src/cli.rs`
3. `src/registry.rs`
4. `src/types.rs`
5. `tests/cli_integration.rs`
6. `README.md`（若其中提及 `import-legacy` 或 `.fast-window-dev-protocol/fast-window-dev-protocol.json`，同步更新）

## 详细要求

### 1. `src/manifest.rs`
- `CANDIDATE_MANIFESTS` 仅保留两条通用候选路径，顺序不变：
  ```rust
  pub const CANDIDATE_MANIFESTS: &[&str] = &[
      "eucli-run.json",
      ".eucli-run/actions.json",
  ];
  ```
- 保留 `discover_manifest(repo_root, explicit_manifest)` 对显式 `--manifest` 相对/绝对路径的支持（任意自定义相对路径，如 `custom/actions.json` 仍可通过显式 `manifest` 字段指定）。
- `parse_action_object` 仍然忽略未知扩展键（保持向后/扩展兼容），仅将注释中的 `legacy storePackage` 措辞改为通用表述（如 `unknown extension keys are ignored`）。
- 更新 `src/manifest.rs` 中的单元测试：
  - 移除 `.fast-window-dev-protocol/fast-window-dev-protocol.json` 的自动发现断言，并新增断言确认仅存在 `.fast-window-dev-protocol/fast-window-dev-protocol.json` 且未传 `explicit_manifest` 时返回 `ManifestNotFound`；
  - 保留“忽略未知扩展键”的解析测试，改用通用路径（如 `eucli-run.json`）与通用扩展字段名（如 `"customMeta": true`）。

### 2. `src/cli.rs`
- 从 `Commands` 枚举中删除 `ImportLegacy` 变体及其分发分支。
- 删除 `handle_import_legacy` 函数及不再使用的导入。

### 3. `src/registry.rs`
- 删除 `import_legacy_registry`、`legacy_app_entry` 以及所有仅服务于旧版导入的私有辅助函数与单元测试。
- 保留 `register_repo`、`unregister_repo`、`load_registry`、`save_registry` 等所有通用注册表功能不变。

### 4. `src/types.rs`
- 删除 `ImportSummary` 结构体（若已无任何引用）。

### 5. `tests/cli_integration.rs`
- 删除 `import-legacy` 相关的集成测试（`import_legacy_non_strict_...`、`import_legacy_strict_...`）。
- 删除基于 `.fast-window-dev-protocol/fast-window-dev-protocol.json` 自动发现的集成测试，替换为验证显式 `--manifest` 指定自定义路径（例如 `custom/actions.json`）且包含未知扩展字段时正常工作的集成测试。
- 保留便携模式测试（可保留“忽略旧环境变量”语义，确保零 `fast-window` 业务耦合）。

### 6. `README.md`
- 检查并删除对 `import-legacy` 和 `.fast-window-dev-protocol/fast-window-dev-protocol.json` 自动探测的说明，确保文档与代码 100% 一致。

## 验收标准
在当前工作目录运行并全部通过（零警告、零失败）：
1. `cargo fmt --check`
2. `cargo clippy --all-targets -- -D warnings`
3. `cargo test`
4. 源码与测试中搜索 `fast-window` / `import-legacy` / `ImportLegacy` / `ImportSummary` 应全部清零（`legacy/` 存档目录除外）。

## 提交规范
完成后在当前分支执行一次干净提交，提交信息：`refactor(eucli-run): remove fast-window manifest fallback and import-legacy`。
