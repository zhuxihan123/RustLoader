# api-selftest — 自测电池示例

这个 mod 不做玩法，只在加载时跑一组断言，把结果写进 `rustloader.log`：

```
SELFTEST case=abi_at_least_24 status=PASS
...
SELFTEST SUMMARY passed=7 failed=0
```

覆盖的 case：能力协商（ABI、Item、Projectile）、注册物品、注册弹幕、绑定弹幕、加配方。
任意 case 失败时 `init` 返回 `Err`，加载器回滚本次注册；`tools/triage_log.py --strict`
会把 FAIL 判红。

## 真机验证

```powershell
# 先按 quickstart 打包安装
python tools/device-test.ps1 -ModId zhuxihan123.rustloader.test.selftest
```

或手动：装包 → 启动游戏 → 看日志最后几行 / 跑 `python tools/triage_log.py --strict <log>`。
