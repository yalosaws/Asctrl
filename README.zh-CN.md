<div align="center">

# Asctrl

**可接入任何 AI agent 的电脑操作框架：本机或远程操作 Windows 电脑。**

[English](README.md) | **简体中文**

[MCP](#快速开始) · [Streamable HTTP](#供托管-agent-使用的-http-连接器) · [JSON Lines](#接入没有-mcp-的-agent) · [远程控制](#远程控制自托管) · [MIT 许可证](LICENSE)

[![Asctrl MCP server](https://glama.ai/mcp/servers/yalosaws/Asctrl/badges/score.svg)](https://glama.ai/mcp/servers/yalosaws/Asctrl)

</div>

**Asctrl 是一个可以接入任何 AI agent 的电脑操作（computer-use）框架。** 把它接到你正在用的 agent 上，无论通过 MCP、Streamable HTTP 还是纯 JSON Lines 子进程，这个 agent 就能看到并操作一台 Windows 电脑：可以是它所在的这台，也可以是通过你自己部署的中继连接的远程电脑。

本机驱动读取 Windows UI Automation 控件、浏览器页面内容和屏幕截图，可以点击、输入、填写表单，在电脑上整段执行操作序列，并报告结果。推理由 agent 负责。

## 为什么选择 Asctrl

- **接入任何 agent。** Claude Code、任何其他 MCP 客户端、通过 Streamable HTTP 接入的托管 agent（访问密钥或带 PKCE 的 OAuth），或者用任何语言写的程序通过 JSON Lines 接入。不需要 SDK，也不绑定模型：模型由 agent 提供，电脑由 Asctrl 提供。
- **内置远程控制。** 用六位配对码，就能让任何 agent 连上任何地方的电脑。流量经 TLS 加密，通过部署在你自己服务器上的中继转发，不依赖第三方云服务。被控电脑前的人能看到会话，一键即可结束，结束后配对码随即更换。
- **快，因为工作在被控电脑上完成。** 计划或 JavaScript 程序在驱动上运行，只在结束、需要询问或某一步失败时才返回，而不是每点一下都要模型往返一次。发布版实测：读取窗口文字 43 毫秒，截图 55 毫秒，一个五步操作的程序约 0.44 秒。
- **经过真实任务检验。** 以 Asctrl 作为唯一电脑操作接口，Claude Code 在浏览器、Windows 设置、Word/Excel/PowerPoint 和 VS Code 中完成了全部 40 个真实任务（40/40），平均每个任务不到 9 次模型调用。每个结果都按任务实际留下的产物检查，而不是听模型自述。详见[发布验证报告](docs/benchmarks.md)（英文）。
- **定位可靠。** 步骤写明要操作的文字（如 `"保存"`、`"收件人"`），驱动通过 UI Automation、页面本身（Chrome DevTools 协议或浏览器扩展）或 OCR 找到它；它自己浏览器里的页面即使被其他窗口遮挡也能操作。计划执行中冒出的弹窗会在步骤之间自动关闭，`expect` 检查结果；某一步失败时，报告会列出窗口控件，agent 可以据此重新规划。
- **越用越省。** 成功运行过的程序会作为技能保存在那台电脑上，以后换上新参数直接再运行，无需重新规划。
- **接口精简。** 只有五个工具（`connect`、`query`、`act`、`exec`、`resume`），agent 学会它们只需很少的 token。
- **默认本机、全程可见。** 控制端默认只与同一台电脑上的驱动通信。屏幕上的悬浮球显示每个会话，不可撤销或会向外发送内容的操作要等电脑前的人点一下才执行，操作日志记录每次操作，`ASCTRL_TOOLS_DENY` 可以移除你不想开放的操作。

## 目录

- [工作原理](#工作原理)
- [运行要求](#运行要求)
- [快速开始](#快速开始)
- [接入没有 MCP 的 agent](#接入没有-mcp-的-agent)
- [五个工具](#五个工具)
- [远程控制（自托管）](#远程控制自托管)
- [安全与隐私](#安全与隐私)
- [故障排查](#故障排查)
- [从源码构建](#从源码构建)
- [许可证](#许可证)

## 工作原理

<p align="center">
  <img src="docs/images/architecture.zh-CN.svg" alt="Asctrl 架构：agent 通过 JSON Lines、MCP stdio 或 Streamable HTTP 连接控制端；控制端直接控制本机，或经可选的自托管中继控制远程电脑。" width="900">
</p>
<p align="center"><sub><b>图 1.</b> 任何 agent 都通过控制端工作；控制端直接操作本机，或经你自己部署的中继操作远程电脑。</sub></p>

| 组件 | 位置 | 作用 |
| --- | --- | --- |
| 驱动 | `agent-app/` | 原生 Windows 程序。读取和操作桌面，执行计划与程序，会话期间在桌面显示悬浮球。 |
| 控制端 | `src/console/` | 通过 MCP stdio、JSON Lines，或带访问密钥和 OAuth 的 Streamable HTTP 提供五个工具。 |
| 中继 | `src/relay/` | 可选的 WebSocket 中继，用六位配对码把控制端和远程驱动配对。 |
| 浏览器扩展 | `browser-extension/` | 可选的未打包 Chromium 扩展，让驱动操作已有浏览器里的标签页。 |

## 运行要求

- Windows x64，已登录的交互式桌面，并安装 WebView2（已在 Windows 11 上测试）。
- 便携包自带 Node.js 运行时。TypeScript 源码可以直接在 Node.js 22.18 或更高版本上运行（推荐 24）。`dist/` 里编译好的 JavaScript（服务端压缩包自带，也可以用 `npm run build` 生成）在 Node.js 20.12 或更高版本上运行，适合仍在用较旧 LTS 的服务器部署中继或 HTTP 连接器。构建发布包需要 24.5 或更高版本。

## 快速开始

1. 从 [Releases](https://github.com/yalosaws/Asctrl/releases) 页面下载 `asctrl-0.3.0-windows-x64.zip`，解压到长期保留的目录，例如 `C:\Tools\Asctrl`。
2. 在 agent 中注册 stdio 服务器。把两个绝对路径改为实际解压位置，之后从任何目录启动 agent 都能使用。

   ```json
   {
     "mcpServers": {
       "asctrl": {
         "command": "C:\\Tools\\Asctrl\\runtime\\node.exe",
         "args": ["C:\\Tools\\Asctrl\\src\\console\\mcp-server.ts"]
       }
     }
   }
   ```

3. 让 agent 调用 `connect`，参数为 `{}`；再调用 `query`，参数为 `{"what":"observe","args":{"max":10}}`，查看桌面窗口和控件。控制端会按需启动自带的驱动，桌面悬浮球显示当前会话。

操作前先确认目标窗口，再把窗口句柄传给 `act`。例如点击某个窗口里的“保存”按钮：调用 `act`，传入 `{"do":"click","args":{"window":12345,"target":"保存"}}`，其中 `12345` 换成观察结果里的句柄。

**校验下载文件。** 发布目录附带 `SHA256SUMS`。用 `Get-FileHash -Algorithm SHA256 <文件路径>` 计算哈希，与其中对应条目比较。

### 发布文件

| 文件 | 内容 |
| --- | --- |
| `asctrl-0.3.0-windows-x64.zip` | 便携包：驱动、Node 运行时、控制端及其依赖、浏览器扩展、第三方声明。推荐从这里开始。 |
| `Asctrl_0.3.0_x64-setup.exe` | 只安装驱动的安装程序。未签名，Windows 可能显示发布者警告。 |
| `asctrl-0.3.0-server.tar.gz` | 部署到自己服务器的控制端、中继和 HTTP 连接器，包含 TypeScript 源码（`src/`）和编译好的 JavaScript（`dist/`）。 |
| `asctrl-0.3.0-source.zip` | 重新构建整个发布所需的全部源码。 |
| `asctrl-0.3.0-driver-notices.zip` | 驱动的第三方依赖声明。单独分发安装程序时请一并提供。 |
| `SHA256SUMS` | 以上文件的校验和。 |

使用安装程序时，在要被控制的电脑上启动已安装的程序。控制端可以连接正在运行的驱动；也可以把 `ASCTRL_DRIVER_EXE` 设为驱动的完整路径，由控制端自动启动。同一时间只有一个控制端持有会话。本机回环连接使用随机令牌，保存在当前用户的 `%LOCALAPPDATA%\Asctrl\local.json`。

便携包的 `docs/driver-notices/` 包含驱动依赖的版本、源码地址和许可文件，`runtime/LICENSE` 是 Node 运行时的许可证，控制端依赖位于 `node_modules/`。

## 接入没有 MCP 的 agent

在解压目录运行 `runtime\node.exe src\console\jsonl.ts`，并在多次调用之间保持该进程运行。按 UTF-8 向标准输入每行写入一个 JSON 对象，从标准输出每个非空行读取一条响应。关闭标准输入即结束会话。任何能读写子进程的语言都可以作为宿主；对于纯文本模型，由宿主执行模型选中的工具，并把结果交还给模型。

```jsonl
{"op":"list"}
{"op":"call","name":"connect","arguments":{}}
{"op":"call","name":"query","arguments":{"what":"observe","args":{"max":10}}}
{"op":"call","name":"act","arguments":{"do":"disconnect"}}
```

`list` 返回五个工具的实时参数定义。每次调用返回 `ok` 和 MCP 的 `result`（文本或图片内容）。格式错误的请求返回 `ok:false` 和错误信息，会话仍可继续接收请求。

下面的 Python 宿主只用标准库。模型可以从返回的工具定义中选择工具并给出参数。

```python
import json
import subprocess
from pathlib import Path

root = Path(r"C:\Tools\Asctrl")
with subprocess.Popen(
    [root / "runtime/node.exe", root / "src/console/jsonl.ts"],
    stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8",
) as bridge:
    def request(message):
        bridge.stdin.write(json.dumps(message) + "\n")
        bridge.stdin.flush()
        line = bridge.stdout.readline()
        if not line:
            raise RuntimeError("Asctrl exited before replying")
        reply = json.loads(line)
        if not reply["ok"]:
            raise RuntimeError(reply.get("error") or reply["result"]["content"])
        return reply

    try:
        request({"op": "call", "name": "connect"})
        screen = request({"op": "call", "name": "query", "arguments": {"what": "observe"}})
        print(screen["result"]["content"][0]["text"])
    finally:
        bridge.stdin.close()
```

## 五个工具

| 工具 | 用途 |
| --- | --- |
| `connect` | 不带参数即控制本机。配置了中继时，传入远程驱动显示的六位配对码。 |
| `query` | 读取控件、截图、文字、窗口、最近事件、文件列表或计划进度。`{"what":"observe","help":true}` 可查看各项操作的说明。 |
| `act` | 点击、按键、填写表单、打开程序、管理文件，或提交一个计划。`{"do":"click","help":true}` 可查看目标和参数的说明。 |
| `exec` | 在驱动上运行 JavaScript 程序，支持循环、断言和调用桌面工具。程序可以中途询问，或停在失败的操作处。 |
| `resume` | 用 `exec` 返回的 ID 回答询问、重试某一步、替换为修正后的操作，或停止程序。 |

### 执行计划

已知的操作序列可以一次发出。例如对标题为“Order form”的窗口调用 `act`，传入以下参数，再用 `query` 和 `{"what":"progress","args":{"waitSec":30}}` 读取执行报告。

```json
{
  "do": "run",
  "args": {
    "window": "Order form",
    "steps": [
      {"fill": {"Name": "Dana", "City": "Taipei"}},
      {"click": "Submit"},
      {"expect": "Submitted"}
    ]
  }
}
```

默认情况下，屏幕一有反应计划就进入下一步。当后续步骤依赖某个特定结果时，加上明确的后置条件（`expect`）。计划失败时，报告会列出该窗口的控件及其引用，agent 可以据此重新规划。

### 稳定操作的建议

- 先观察目标窗口，再把窗口句柄传给下一步操作。窗口句柄能区分标题相近的程序；新获取的元素引用（如 `e12`），或带 `role`、`nth` 的标签，能指定具体控件。标签匹配到多个控件时，检查返回的候选项。
- 坐标以最近一次截图为准。窗口大小或截图范围变化后，重新截图。只需要标签、字段值或确认信息时，优先读取窗口文字。
- `set_value` 可以把复选框设为指定状态、选择列表项或替换文字。按按钮用 `click`。`wait_for` 和计划里的 `expect` 让桌面自己判断操作何时完成。
- 程序中可以使用 `look`、`read`、`click`、`fill`、`keys`、`expect` 和 `ask`。程序状态为 `done`、`stuck`、`asking` 或 `running`。遇到 `stuck`，先检查失败的操作及其候选项再重试；遇到 `asking`，把答案传给 `resume`。成功结束的程序会作为技能保存在那台电脑上：用 `learn: {name, description}` 给它命名，以后用 `skill` 和新的 `args` 再次运行；一次性程序传 `learn: false`。
- Asctrl 隔离浏览器中的页面即使被其他窗口遮挡也能操作。要操作已有的 Chromium 浏览器，加载 `browser-extension/` 中的未打包扩展。扩展会申请调试权限来操作标签页，并通过运行中的驱动注册的 Native Messaging 主机与其通信。

## 远程控制（自托管）

在两端都配置中继之前，远程控制是关闭的。请使用你自己掌控的服务器和域名。解压 `asctrl-0.3.0-server.tar.gz`，用 Node.js 20.12 或更高版本运行 `npm ci --omit=dev`，然后在该目录启动服务。下面的命令运行 `dist/` 里编译好的 JavaScript；在 Node.js 22.18 或更高版本上，也可以直接运行 `src/` 下对应的 `.ts` 文件。不用压缩包的话，同样的程序也可以从 npm 获取，包名是 `@yalosaws/asctrl`：`npx -p @yalosaws/asctrl asctrl-relay` 运行中继，`asctrl-http` 运行 HTTP 连接器（密钥用 `asctrl-http keys add my-agent` 添加），`asctrl-mcp` 运行 MCP stdio 控制端。以下示例使用 POSIX shell 语法，长期运行的进程请分别放在独立的终端或服务单元中。

1. **启动中继。** 生成一个随机共享密钥，通过服务环境变量提供；没有 `RELAY_TOKEN` 时中继拒绝启动（只有在封闭的测试网络里才设置 `RELAY_ALLOW_NO_TOKEN=1`）。`PORT` 默认为 `8787`，`RELAY_HOST` 默认为 `127.0.0.1`。

   ```sh
   export RELAY_TOKEN="$(node -p "require('node:crypto').randomBytes(32).toString('hex')")"
   node dist/relay/server.js
   ```

2. **通过 TLS 反向代理发布 `/relay`**，证书需被驱动和控制端信任。下面的 Caddy 示例同时转发可选的 HTTP 连接器。把 `access.example.com` 换成你的域名。

   ```caddyfile
   access.example.com {
       handle /relay {
           reverse_proxy 127.0.0.1:8787
       }
       handle {
           reverse_proxy 127.0.0.1:8788 {
               flush_interval -1
           }
       }
   }
   ```

3. **在被控 Windows 电脑上**，退出正在运行的驱动，然后带上中继地址重新启动。

   ```powershell
   .\driver\asctrl-agent.exe --relay wss://access.example.com/relay
   ```

   要长期保存该设置，可以为当前用户设置 `ASCTRL_RELAY_URL`，或在驱动旁边创建只含该地址的 `relay.txt`。优先级为：命令行参数 > 环境变量 > 文件。中继连接就绪后，悬浮球会显示配对码。未加密的 WebSocket 只允许用于本机回环。

4. **在控制端**，为 stdio 或 JSON Lines 控制端进程设置 `RELAY_URL=wss://access.example.com/relay` 和相同的 `RELAY_TOKEN`。调用 `connect`，传入 `{"code":"123456"}`，把示例换成远程电脑当前显示的配对码。要让电脑恢复为仅本机控制，删除它的中继配置并重启驱动。

**私有证书颁发机构（CA）。** 在 Windows 驱动上把 `ASCTRL_RELAY_CA_FILE` 设为包含该 CA PEM 证书的绝对路径，驱动连接中继时将以该文件作为信任根。启动外部 Node 控制端前，把 `NODE_EXTRA_CA_CERTS` 设为同一个 CA 文件。双方仍会校验服务器证书和主机名。

### 供托管 agent 使用的 HTTP 连接器

在服务器上另起一个进程运行连接器，`RELAY_TOKEN` 与中继的密钥相同。创建访问密钥并妥善保管，然后启动连接器。管理密钥和运行服务时使用同一个持久化的 `ASCTRL_DATA_DIR`。

```sh
export ASCTRL_DATA_DIR="$PWD/data"
node dist/console/mcp-http.js keys add my-agent
PUBLIC_URL=https://access.example.com RELAY_URL=ws://127.0.0.1:8787 node dist/console/mcp-http.js
```

在 agent 中配置 Streamable HTTP MCP 地址 `https://access.example.com/mcp`。agent 可以把访问密钥作为 Bearer 令牌发送，也可以使用 OAuth 发现、动态客户端注册和 PKCE。之后用配对码调用 `connect`；HTTP 连接器始终连接已配对的驱动。`node dist/console/mcp-http.js keys revoke my-agent` 会吊销该密钥及其 OAuth 令牌。连接器默认监听 `127.0.0.1:8788`。

## 安全与隐私

- **控制端以运行驱动的 Windows 用户权限执行操作**，包括 shell 和文件访问，因此能做到该账户通过其应用程序能做的一切。请把配对码、中继令牌和连接器密钥当作凭据保管。中继会转发控制流量，因此必须信任中继的运营者。
- **被控电脑上的用户始终掌握主动权。** 悬浮球显示会话状态；点击它并选择 **End session**（结束会话）即可断开控制端。远程会话结束后会更换配对码，10 分钟内没人使用的配对码也会自动更换（驱动上的 `ASCTRL_CODE_TTL_MIN`，设为 `0` 则不更换）；在悬浮球菜单里点 **New code** 可以立即换一个。同时按住左右两个 Alt 键可退出驱动。Windows 提权（UAC）提示由用户本人处理：驱动在交互式桌面上工作，无法点击安全桌面或锁屏界面。
- **高危操作需要确认。** 不可撤销的操作（删除、卸载、破坏性的 shell 命令、重启）或会向外发送内容的操作（发送、提交、付款、在聊天窗口按 Enter）会等电脑前的人在悬浮球上点 **Allow**；2 分钟内没有回应或点了 **Deny**，操作就不执行，并告知 Agent。在计划和程序内部同样如此。驱动上的 `ASCTRL_CONFIRM` 决定哪些级别需要确认：`external,irreversible`（默认）、`external`，或者无人值守时设为 `off`。悬浮球菜单里的开关可以临时开启或关闭确认，直到驱动退出为止；只有在没有 Agent 连接时才能关闭，这样正在操作电脑的 Agent 无法自己把它关掉。
- **操作日志。** 驱动把操作元数据记录在 `%LOCALAPPDATA%\Asctrl\actions.log`，包括是否询问过电脑前的人以及对方的回答。
- **限制可用工具。** `ASCTRL_TOOLS_DENY` 接受逗号分隔的操作名。在控制端设置时，这些操作不会出现在工具发现中；在驱动上设置时，驱动会拒绝这些原生操作，包括程序内部的调用。
- **可选的决策模型。** 当步骤中的文字匹配到多个控件或一个都没有时，可以由决策模型来选择，而且只在它有把握时才替 Agent 做决定。只有在控制端配置了以下之一才会启用：
  - `NACE_API_KEY`：把候选控件或窗口文字发送到 Nace 的 `https://console.nace.ai/v1/systemone`。
  - 任意 OpenAI 兼容接口，比如本机的 Ollama、vLLM 或 llama.cpp：`ASCTRL_DECISION_BASE_URL`（例如 `http://127.0.0.1:11434/v1`）、`ASCTRL_DECISION_MODEL`，需要时再加 `ASCTRL_DECISION_API_KEY`。置信度取自回答的 logprobs；不提供 logprobs 的接口会让模型自评，并按更保守的方式计算。小模型的判断不如专门的模型稳定。

  两者都不设置，这部分不会有任何数据离开本机，本机控制和普通桌面操作照常工作。
- **影响定位效果的因素。** 默认屏幕截图显示前台合成画面；针对窗口的截图可以使用 Windows Graphics Capture 读取被遮挡的窗口。OCR、显示缩放以及应用程序暴露的无障碍信息都会影响控件定位。

## 故障排查

| 现象 | 检查项 |
| --- | --- |
| 驱动已启动但不显示配对码 | 打开悬浮球菜单。“Local control only”表示驱动没有配置中继。如果配置的地址或证书有问题，这里会显示中继连接错误。 |
| 找不到本机驱动 | 确认便携包已完整解压，或把 `ASCTRL_DRIVER_EXE` 指向已安装的可执行文件。控制端要与驱动以同一个 Windows 用户运行。 |
| 找不到远程配对码 | 确认驱动和控制端使用同一个中继，代理允许该路径上的 WebSocket 升级，并且驱动已进入配对状态。 |
| 已有其他控制端在使用 | 在悬浮球上结束当前会话，或从该控制端断开，然后重新连接。 |
| 托管客户端收到 HTTP 401 | 检查连接器的访问密钥或 OAuth 令牌。中继令牌用于连接器向中继认证，不是客户端凭据。请使用以 `/mcp` 结尾的完整连接器地址。 |

## 从源码构建

需要 Windows x64、Node.js 24.5 或更高版本、Rust、Visual Studio C++ 构建工具和 WebView2。在仓库根目录（或解压后的 `asctrl-0.3.0-source.zip`）用 PowerShell 运行：

```powershell
npm ci
.\scripts\package.ps1
```

脚本会构建界面和 Tauri 驱动，并把便携 ZIP、安装程序、驱动第三方声明、服务端压缩包、源码 ZIP 和 `SHA256SUMS` 写入 `dist/release/0.3.0/`。在源码目录中也可以直接运行控制端：MCP stdio 用 `node src/console/mcp-server.ts`，JSON Lines 用 `node src/console/jsonl.ts`。`npm run build` 会把同样的代码编译成 JavaScript 写入 `dist/`，可在 Node.js 20.12 或更高版本上运行。

### 测试

| 覆盖范围 | 在仓库根目录运行的命令 |
| --- | --- |
| TypeScript 与控制端回归测试 | `npm run typecheck` 和 `node --test test/regressions.ts` |
| 原生测试与 lint | `cargo test --manifest-path agent-app/src-tauri/Cargo.toml --locked --release --all-targets` 和 `cargo clippy --manifest-path agent-app/src-tauri/Cargo.toml --locked --release --all-targets -- -D warnings` |
| HTTP、OAuth、stdio 和中继 | `npm run test:http` 和 `node test/relay-limit.ts` |
| 当前 Node.js（20.12 或更高）上的编译产物 | `npm run build` 和 `node test/dist.mjs` |
| 解压后的便携包本机冷启动 | `./test/portable.ps1 -Bundle <解压目录>` |
| 驱动端到端测试 | `npm test` |
| 真实桌面任务与延迟 | `npm run bench` 和 `npm run timing` |
| 浏览器、窗口和程序测试套件 | `node test/<suite>.ts`，可选 `windows`、`page`、`programs`、`skills`、`presence`、`tools`、`log`、`run`、`electron`、`ext` |
| 录制的悬浮球动画回归 | `node test/fxcheck.ts test/fx/p4-v1.fxlog test/fx/p4-v2.fxlog --check` |
| Agent 基准测试（40 个任务） | `node test/p0/run.ts --model sonnet` |
| 完整桌面套件、WSS 配对与剪贴板 | `npm run test:desktop`（需要 PATH 中有 OpenSSL，以及支持扩展的测试浏览器） |

桌面测试套件会占用键盘、鼠标和前台窗口。请一次只运行一个，并在专用的测试桌面上运行。

- **扩展套件：** 把 `ASCTRL_EXT_TEST_EXE` 指向解压后的 Chrome for Testing `chrome.exe`。其沙箱必须能读取浏览器目录；如果 Chrome 报告 “Sandbox cannot access executable”，请为该目录授予应用程序包标识的读取和执行权限。
- **Electron 套件：** `ASCTRL_ELECTRON_TEST_EXE` 可以指向 VS Code 官方 ZIP 版。已安装的 VS Code 若有待完成的更新，可能无法打开新窗口。
- **P0 agent 基准测试：** 需要已登录的 Claude Code、可用的浏览器、Windows 设置、桌面版 Word、Excel、PowerPoint 和 VS Code。它检查每个任务留下的实际结果，并把延迟、工具调用次数和 token 用量记录到 `test/out/p0-*.jsonl`。`--dry` 只验证任务准备和反向检查；`--root <路径>` 测量另一份代码，`--tools full` 使用旧版的多工具接口。

## 许可证

Asctrl 以 [MIT 许可证](LICENSE)发布。第三方组件保留各自的许可证，见便携包中的 `docs/driver-notices/` 以及 Node.js 的 `runtime/LICENSE`。
