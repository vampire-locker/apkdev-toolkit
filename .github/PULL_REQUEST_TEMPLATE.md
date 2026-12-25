## Summary / 变更说明

<!-- Briefly describe what this PR changes and why. -->

## Type of Change / 变更类型

- [ ] Bug fix / 问题修复
- [ ] New feature / 新功能
- [ ] UI or UX polish / 界面与交互优化
- [ ] Documentation / 文档更新
- [ ] Build, CI, or tests / 构建、CI 或测试

## Verification / 验证记录

- [ ] `node --test tests/*.test.mjs`
- [ ] `python3 -B -m unittest discover -s tests`
- [ ] `cargo test --manifest-path src-tauri/Cargo.toml --locked`
- [ ] `python3 -B .github/scripts/check_release.py versions`
- [ ] `npm run build`
- [ ] Verified in both Light & Dark themes and Simplified Chinese & English locales (for UI changes)

## Checklist / 提交前检查

- [ ] No real keys, keystores, APKs, logs, or personal file paths are committed.
- [ ] If dependencies changed, `THIRD_PARTY_NOTICES.txt` and lockfiles were updated accordingly.
- [ ] User-facing docs (`README.md` / `README.en.md` / `docs/`) were updated if behavior changed.
