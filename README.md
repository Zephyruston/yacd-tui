# yacd-tui

`yacd-tui` 是一个用 [Ratatui] 写的 Clash / Mihomo 终端仪表盘，功能和交互参考 [yacd]。

## 运行

```sh
cargo run -- --url http://127.0.0.1:9090 --secret your-clash-secret
```

也可以用环境变量：

```sh
YACD_TUI_URL=http://127.0.0.1:9090 \
YACD_TUI_SECRET=your-clash-secret \
cargo run
```

`--url` 对应 Clash 配置里的 `external-controller`，`--secret` 对应 Clash API secret。没有设置 secret 的后端可以省略 `--secret`。

## 页面

- `Overview`：实时上传/下载速度、累计连接流量、流量曲线和当前后端状态。
- `Proxies`：当前代理组的节点选择区，和 yacd Web UI 中点击某个组展开后选择节点的逻辑一致。
- `Connections`：活动连接列表，支持暂停刷新、关闭单个连接和关闭全部连接。
- `Rules`：规则列表和规则提供者列表。
- `Logs`：实时日志流，支持暂停和筛选。
- `Config`：常用 Clash 配置项编辑，包括模式、日志等级、端口和 `allow-lan`。
- `Help`：快捷键说明。

## Proxies 页逻辑

Proxies 页不会把所有节点按名字混在一起切换。它始终有一个“当前代理组”：

- `h` / `l` 切换当前代理组。
- 列表里只显示当前代理组 `all` 里的节点，顺序使用 Clash API 返回顺序。
- `j` / `k` 选择节点。
- `Enter` 将当前代理组切换到选中的节点。
- `d` 测当前节点延迟。
- `D` 测当前可见节点延迟。
- `/` 可以筛选当前组里的节点。

页面标题会显示当前组和当前已选节点，例如：

```text
Proxy Group Proxy -> HK-01
```

## 快捷键

| 快捷键 | 功能 |
| --- | --- |
| `Tab` / `Shift-Tab` | 切换页面 |
| `j` / `k` 或方向键 | 移动光标 |
| `h` / `l` | 在 Proxies 页切换代理组 |
| `/` | 筛选当前页面 |
| `Esc` / `Enter` | 退出筛选或编辑状态 |
| `r` | 刷新数据 |
| `Enter` | 执行当前项主操作 |
| `d` / `D` | 测当前节点 / 当前可见节点延迟 |
| `t` / `T` | 切换主题 |
| `u` / `U` | 更新 provider / 对 proxy provider 做 healthcheck |
| `p` | 暂停或恢复连接/日志刷新 |
| `x` / `X` | 关闭当前连接 / 关闭全部连接 |
| `e` | 编辑 Config 页当前字段 |
| `?` | 打开帮助页 |
| `q` / `Ctrl-C` | 退出 |

## 已实现

- Clash HTTP API 调用和 WebSocket 流式数据。
- 代理组节点切换。
- 节点延迟测试。
- 连接查看和关闭。
- 规则和 provider 查看。
- 日志实时展示。
- 常用配置编辑。
- Ratatui 主题切换。

## License

Copyright (c) Zephyruston <1351688749@qq.com>

This project is licensed under the MIT license ([LICENSE] or <http://opensource.org/licenses/MIT>)

[LICENSE]: ./LICENSE
[Ratatui]: https://ratatui.rs
[yacd]: https://github.com/haishanh/yacd
