# LanMesh 相册连拍去重与择优机制设计文档

> **定位**：将 WorkBuddy 实践中沉淀的“连拍同内容组、代表卡复用、组内唯一「精选」、结构化检索”规则，从 **Prompt 软记忆约束** 下沉为 **LanMesh 数据管理层（`lanmesh_content.db`）+ MCP 工具协议** 的确定性能力，兼顾 AI 审美择优的灵活性与桌面端相册的堆叠管理体验。

---

## 1. 背景与现状问题

### 1.1 现有长期约定回顾
目前在 WorkBuddy 中通过记忆与人工规则维持以下约定：
- **同内容组判定**：同机位/同姿势的预留连拍帧归为同内容组；完全同字节的副本直接 `skip`。
- **文案复用**：一组只写一份中文描述，代表卡写完整 `summary` / `key_takeaways`，备选帧复用同一份并在标题追加「（备选N）」，`related_hashes` 必含代表卡。
- **「优」唯一性**：严格限定为组内唯一最佳帧（对焦清晰、无闭眼遮挡、主体完整、构图端正、表情自然、光线好）；单张无组内竞争的照片不加「优」。
- **标签放置**：固定中文字符串 `优`、`连拍代表`（与「优」同张）、`连拍备选` 统一放进 `items[].entities[]`，保留 `连拍` 与场景标签（如 `上学出门`、`长沙出行`），不塞入 `triage_intent` / `key_takeaways`。

### 1.2 纯靠“记忆 + 标签”在当前架构下的 4 个痛点
1. **发工单会拆散连拍组**
   `lanmesh_next_organize_batch` 目前按 `files.modified_at DESC` 线性切分 `batch_size`。一组 8 张连拍可能被切到前后两批中，导致 AI 跨批次无法感知完整的组内竞争，容易出现同一组选出多个「优」，或后半批漏掉 `related_hashes`。
2. **单字标签「优」在当前 FTS5 检索中不可靠**
   `db_kb.rs` 的 `build_fts_queries` 对长度 ≥ 2 的实词才构造精确 `AND` 查询，单字「优」不会进入 `core_terms`：
   - 搜 `「优」+ 长沙出行` 时，精确通道实际上只按 `长沙出行` 检索，「优」无法起到硬过滤作用；
   - 单搜「优」时走全文宽泛匹配，摘要或正文中含“优秀、优先、优雅、优惠”的非照片/非最佳帧也会被召回。
3. **`related_hashes` 缺少方向性，检索结果被备选刷屏**
   `lanmesh_submit_organize_result` 将 `related_hashes` 存为无方向的普通 `relation` 超边，无法区分“谁是代表、谁是备选”。普通检索时同组多张备选卡会与代表卡平权混排，挤占前排结果位。
4. **确定性不变量交给大模型维护，成本高且易漂移**
   “备选帧复制文案”、“标题加（备选N）”、“单张禁标优”、“每组有且仅有 1 张优”均属于确定性逻辑。让 AI 重复生成相同长文本并手动对齐 hash，既消耗输出 Token，批量大时也难免出现遗漏或冲突。

---

## 2. 核心分类模型：如何区分 4 种“一样的图”

在数据管理与整理流程中，将“看起来相似或重复”的照片明确划分为 4 个层级，避免概念混淆：

| 层级 | 类型 | 判定特征 | 处理策略 | 是否入组 | 是否标「精选」 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **L0** | 同字节完全重复 | `file_hash` 完全一致 | 索引/文件层天然归并或直接 `skip` | 否 | 否 |
| **L1** | 同机位/同姿势连拍帧 | 拍摄时间接近 + 构图/姿态高度相似 | 建立连拍内容组：1 张 `primary` + N 张 `alternate` | **是** | **仅组内唯一 `primary`** |
| **L2** | 同场景不同构图/不同瞬间 | 同时间段/同地点，但机位、景别或动作已明显变化 | 不进连拍组，归入同一 `kb_topics` 与相同场景实体标签 | 否 | 否 |
| **L3** | 单张无竞争照片 | 独立抓拍，无同内容连拍竞争帧 | 作为独立卡片保存 | 否 | 否（但在“去重精选流”中保留） |

---

## 3. 数据管理层设计（基于 `lanmesh_content.db`）

所有新增结构均落在现有内容库 `lanmesh_content.db` 中，与 `files`、`photo_metadata`、`kb_document_cards`、`kb_hyperedges` 同库，确保单事务原子提交与零跨库 JOIN 开销。

### 3.1 `photo_metadata` 扩展字段
在现有 `photo_metadata` 表（已含 `taken_at`、`width`、`height`、`orientation` 等）上增量扩展两个轻量指纹字段：
- `dhash INTEGER`（可选，64-bit 差异感知哈希）：在生成缩略图或后台巡检时顺手计算，用于计算两张图的汉明距离（视觉相似度），几乎无额外解码成本。
- `sharpness_score REAL`（可选，清晰度参考分）：如拉普拉斯方差粗分，作为辅助参考信号展示给 AI，不替代 AI 的综合审美判断。

### 3.2 新增主表：`media_groups`（媒体内容组）
用于显式记录每一组“同机位/同姿势连拍帧”或“近似重复图”的组级元数据：

| 字段名 | 类型 | 约束/默认值 | 说明 |
| :--- | :--- | :--- | :--- |
| `group_id` | `TEXT` | `PRIMARY KEY` | 稳定组 ID（如 `grp_<uuid>` 或确定性前缀 ID） |
| `group_type` | `TEXT` | `NOT NULL DEFAULT 'burst'` | 组类型：`burst`（连拍同内容）/ `near_dup`（近似图）/ `manual`（人工建组） |
| `primary_hash` | `TEXT` | `NOT NULL` | 当前组内唯一代表卡（`精选` + `连拍代表`）的 `file_hash` |
| `member_count` | `INTEGER` | `NOT NULL DEFAULT 0` | 组内成员总数（冗余缓存，随成员变更同步更新，有效组 ≥ 2） |
| `source` | `TEXT` | `NOT NULL DEFAULT 'ai_confirmed'` | 分组来源：`auto_candidate`（服务端预聚候选）/ `ai_confirmed`（AI 确认）/ `user_locked`（用户手动锁定） |
| `created_at` | `INTEGER` | `NOT NULL` | 创建时间戳 |
| `updated_at` | `INTEGER` | `NOT NULL` | 最后更新时间戳 |

### 3.3 新增成员表：`media_group_members`（组内成员与角色）
用于建立组与照片之间的有方向关系（明确代表与备选序号）：

| 字段名 | 类型 | 约束/默认值 | 说明 |
| :--- | :--- | :--- | :--- |
| `group_id` | `TEXT` | `NOT NULL` | 关联 `media_groups.group_id` |
| `file_hash` | `TEXT` | `PRIMARY KEY`（或 `UNIQUE`） | 照片 `file_hash`；强制一张图最多属于一个连拍组，防止多头归属 |
| `role` | `TEXT` | `NOT NULL` | 组内角色：`primary`（代表）/ `alternate`（备选） |
| `alt_index` | `INTEGER` | `NOT NULL DEFAULT 0` | 备选序号：代表帧为 `0`，备选帧按拍摄时间/文件名升序为 `1, 2, 3...` |
| `taken_at` | `INTEGER` | `NULL` | 冗余拍摄时间，便于组内排序 |
| `hamming_dist` | `INTEGER` | `NULL` | 与代表帧的 `dhash` 汉明距离（如已知） |
| `diff_note` | `TEXT` | `NULL` | 备选帧的简短差异备注（如“轻微闭眼”“边缘略糊”，仅用于组内对比，不污染主摘要） |
| `added_at` | `INTEGER` | `NOT NULL` | 入组时间戳 |

### 3.4 实体关系图（ER Diagram）

```mermaid
erDiagram
    files ||--o| photo_metadata : "1:1 元数据与dhash"
    files ||--o| kb_document_cards : "1:1 知识卡片"
    media_groups ||--|{ media_group_members : "1:N 组内成员 (成员数>=2)"
    media_groups ||--|| files : "primary_hash 指向唯一代表"
    media_group_members ||--|| files : "file_hash 唯一归属"
```

### 3.5 核心数据不变量（由服务端事务强制保证）
1. **单图单组约束**：任意 `file_hash` 在 `media_group_members` 中至多出现一次。
2. **唯一代表约束**：任意 `media_groups` 记录中，有且仅有 1 条成员的 `role = 'primary'` 且 `alt_index = 0`，并且 `media_groups.primary_hash` 必须等于该成员的 `file_hash`。
3. **最小成组约束**：有效组必须满足 `member_count >= 2`。若因文件删除或用户拆组导致只剩 1 张，服务端自动解散该组并清除其 `连拍代表` / `精选` 状态，退回普通单张（L3）。
4. **单源文案同步**：备选帧的 `executive_summary`、`key_takeaways`、场景 `entities` 均由服务端直接从 `primary` 卡复制同步，标题由服务端统一按 `代表卡标题 + （备选N）` 规则生成。
5. **状态标签派生（过渡兼容）**：`精选`、`连拍代表`、`连拍备选`、`连拍` 不再依赖 AI 手工拼写，而由服务端在落库时根据 `role` 自动派生写入或同步更新（双字 `精选` 也可正常进入 FTS5 `core_terms` 精确检索）。

---

## 4. MCP 协议与端到端工作流设计

核心分工：**服务端（Rust + SQLite）负责“聚组提示、整组派发、不变量校验、文案复用、检索折叠”；AI 负责“看图判断是否为同组、审美择优、撰写一份高质量中文描述与场景标签”。**

```mermaid
flowchart LR
    A["1. 预聚类发工单 (next_organize_batch)"] --> B["2. AI 看图裁决与择优"]
    B --> C["3. 结构化收作业 (submit_organize_result)"]
    C --> D["4. 事务内校验+复用+建组"]
    D --> E["5. 折叠检索与相册堆叠 (search_kb / UI)"]
```

### 4.1 发工单：`lanmesh_next_organize_batch` 升级
- **按拍摄时间优先排序**：媒体工单从 `ORDER BY f.modified_at DESC` 优化为 `ORDER BY COALESCE(pm.taken_at, f.modified_at) DESC, f.file_name ASC`，避免因文件拷贝/导出时间乱序而打散连拍。
- **轻量预聚类（Heuristic Pre-clustering）**：
  - 对未整理图片按“同目录 + 相近拍摄时间窗（如相邻间隔 ≤ 10 秒）+（二期叠加）`dhash` 汉明距离阈值”预先聚合成 `candidate_groups`。
- **整组不拆包派发**：
  - 凑批时以候选组为最小单元；即使加上下一组会略微超出 `batch_size`（如设软上限），也保证整组完整下发给同一批次，杜绝跨批拆分。
- **附带辅助信号**：
  - 在返回体中为每张图附带 `taken_at`、`size_bytes`、可选 `sharpness_score` 及 `candidate_group_id`，帮助 AI 快速识别连拍关系；AI 仍有权在看图后**拆组**（实际不同构图）或**跨候选合并**。

### 4.2 收作业：`lanmesh_submit_organize_result` 升级
允许 AI 按“组”或“引用代表卡”的方式提交，大幅减少重复输出：

- **支持组式提交结构（示意）**：
  - 代表卡照常提交完整的 `title`、`summary`、`key_takeaways`、`entities`（仅需填写场景/人物/事件标签，无需手填状态字）。
  - 备选帧只需提交 `file_hash`、`burst_primary_hash`（指向代表卡）和可选的 `diff_note`（如“眨眼”），或直接包在代表卡的 `burst_alternates` 数组里提交。
- **服务端事务内自动完成以下动作**：
  1. 校验 `burst_primary_hash` 必须在同一批次或已入库卡片中存在，且最终成组数量 ≥ 2。
  2. 为代表卡自动写入 `media_groups` 与 `media_group_members (role='primary', alt_index=0)`。
  3. 为所有备选帧按拍摄时间/文件名排序分配 `alt_index = 1..N`，生成标题 `{代表卡标题}（备选{N}）`。
  4. 自动把代表卡的 `summary`、`key_takeaways`、`triage_intent`、场景 `entities`、所属 `topic` 复制给每张备选帧，并同步写入 FTS5 索引。
  5. 服务端自动为代表卡追加 `["精选", "连拍代表", "连拍"]`、为备选帧追加 `["连拍备选", "连拍"]`（并确保单张照片绝不会出现这些标签）。
  6. 自动建立双向关联超边或组关系，不再依赖 AI 手写长串 `related_hashes`。

**请求示例（概念示意）：**
```json
{
  "items": [
    {
      "file_hash": "hash_best",
      "action": "card",
      "media_type": "image",
      "title": "橘子洲头江边合影",
      "summary": "一家三口在橘子洲头江边护栏前合影，背景为湘江与城市天际线，光线通透，人物表情自然。",
      "key_takeaways": ["人物对焦清晰", "无闭眼遮挡", "背景天空曝光均衡"],
      "entities": ["长沙出行", "橘子洲", "合影"],
      "topic_name": "2026 长沙出行",
      "burst_alternates": [
        { "file_hash": "hash_alt_1", "diff_note": "人物轻微眨眼" },
        { "file_hash": "hash_alt_2", "diff_note": "路人入镜遮挡右侧" }
      ]
    }
  ]
}
```

### 4.3 检索：`lanmesh_search_kb` 结构化折叠与筛选
不再让 AI 仅靠文本标签碰 FTS5 的运气，而是给 `lanmesh_search_kb` 增加明确的结构化参数：
- `collapse_bursts: boolean`（默认 `true`）：同组连拍默认只返回 `primary` 代表卡，结果中附带 `group_id`、`alternates_count` 和 `alternate_hashes`，彻底消除备选帧刷屏。
- `burst_filter: "curated" | "burst_best_only" | "all"`（默认 `"curated"`）：
  - `curated`（场景精选视图）：返回“所有连拍组的代表卡 + 所有独立单张（L3）”，折叠全部备选帧；
  - `burst_best_only`（仅连拍择优视图）：严格只返回发生过组内竞争的 `primary` 代表卡；
  - `all`（全量视图）：展开全部照片，同时每张备选卡都附带 `primary_hash` 与 `alt_index`，方便直接回溯代表卡。

### 4.4 组内换选最佳帧（事后可修正）
支持通过 MCP 工具或桌面端 UI 调用“切换最佳帧”操作（如 `set_group_primary(group_id, new_primary_hash)`）：
- 原子交换原 `primary` 与新 `primary` 的角色；
- 重新按顺序编号所有备选帧的 `alt_index` 与「（备选N）」标题；
- 将原代表卡的权威 `summary` / `key_takeaways` / 场景标签继承给新代表卡并同步派生态标签，保证数据始终自洽。

---

## 5. 反哺桌面端相册 UI 与存储清理

数据层建立 `media_groups` 后，桌面端相册（`NatureAlbumGalleryView` 等）可直接获得以下能力：
1. **连拍堆叠展示**：时间线/瀑布流默认只展示代表帧，右上角显示堆叠角标（如 `精选 ×4`），相册瞬间清爽。
2. **组内对比视图**：点击堆叠卡片进入组内平铺对比，展示拍摄时间差、文件大小、AI 差异备注（`diff_note`），支持用户一键“设为最佳”。
3. **安全清理备选帧**：提供“保留最佳、清理其余备选帧（移入回收站或确认删除）”的批量瘦身入口，释放本地与网盘空间。

---

## 6. 历史数据平滑迁移与分期实施路线

### 6.1 历史卡片幂等回填
针对之前已按旧规则提交到 `kb_document_cards` 与 `kb_hyperedges` 的历史数据，可编写一次幂等迁移脚本：
1. 扫描 `entities_json` 中含 `连拍代表` 或 `优` 的照片卡片；
2. 顺着 `kb_hyperedges`（`edge_type = 'relation'`）找到同组含 `连拍备选` 的关联 `file_hash`；
3. 自动写入 `media_groups` 与 `media_group_members`（按标题中的 `（备选N）` 或 `taken_at` 还原 `alt_index`），并将历史卡片中的 `优` 统一归并替换为 `精选`；
4. 检查历史异常（如无代表卡的孤立备选、或单张误标「优」），输出清单或自动修正。

### 6.2 分期实施建议
- **Phase 1（数据底座 + 收作业确定性）**：落地 `media_groups` / `media_group_members` 表；升级 `lanmesh_submit_organize_result` 支持组式提交、自动文案复用与不变量校验；完成历史数据回填。
- **Phase 2（发工单不拆组 + 结构化检索）**：升级 `lanmesh_next_organize_batch` 按拍摄时间 + 时间窗预聚类整组派发；升级 `lanmesh_search_kb` 支持 `collapse_bursts` 与 `burst_filter`。
- **Phase 3（视觉指纹 + 相册 UI）**：在缩略图阶段补齐 `dhash` 汉明距离预聚类；在桌面端相册实现连拍堆叠、组内对比与一键换选/清理。

---

## 7. 已确认的产品口径（已拍板）

| 序号 | 决策点 | 已确认方案 |
| :--- | :--- | :--- |
| **1** | **代表帧标签用词** | 采用双字 **`精选`** 替代原单字 `优`（不仅语义更清晰，也能正常进入 `db_kb.rs` 的 FTS5 `core_terms` 精确检索）。历史卡片中的 `优` 在迁移时统一归并为 `精选`。 |
| **2** | **“场景精选”检索口径** | 默认 `curated` 视图返回 **`连拍代表 + 独立单张`**（折叠备选帧，避免漏掉精彩单拍）；同时保留 `burst_best_only` 参数支持仅查看发生过组内竞争的连拍最佳帧。 |
| **3** | **标签派生与兼容** | 服务端在落库事务中自动向 `entities[]` 派生并同步 `精选 / 连拍代表 / 连拍备选 / 连拍`，无需 AI 手填；结构化查询走 `media_groups` 字段。 |
| **4** | **预聚类实施节奏** | 一期先用 **`taken_at` 时间窗 + 同目录** 做轻量预分组（零算力开销），Phase 3 再补充 64-bit `dhash` 视觉相似度。 |

---

## 8. 照片与视频全链路演进规划（已纳入方案）

在 Phase 1 + Phase 2 已打通「连拍建组、代表/备选自动展开、切换最佳、折叠检索」的基础上，后续围绕 **“AI 看图更省 Token、线索更准、全媒体检索更精细”** 规划以下 6 项演进能力：

### 8.1 连拍/相似图拼图对比卡（Contact Sheet）
- **核心机制**：扩展 `lanmesh_prepare_media_visual` 支持批量传入 `file_hashes: string[]`（建议 2~9 张）。服务端自动将多张图按 2×2 / 2×3 / 3×3 网格拼接为单张轻量对比图，并在每格左上角叠加序号角标（`#1`、`#2`、`#3`…）以及拍摄时间差、分辨率等元信息。
- **两种触发闭环**：
  1. **服务端预聚触发**：AI 收到 `lanmesh_next_organize_batch` 返回的 `candidate_groups` 后，直接把整组 `member_hashes` 一次传给 `lanmesh_prepare_media_visual` 生成拼图，同屏一次看图即可比对表情、闭眼、遮挡与构图，直接选出唯一 `精选`。
  2. **AI 自主发现触发**：即便不在 `candidate_groups` 里（例如相隔几分钟的重拍同构图），AI 在浏览或检索中发现疑似相似图时，也可主动调用批量拼图接口同屏核验；确认同内容后，直接调用 `lanmesh_submit_organize_result`（传 `burst_alternates` 或 `burst_primary_hash`）合并归组。

```mermaid
flowchart LR
    A["候选连拍组 或 AI 发现疑似相似"] --> B["调用 prepare_media_visual(file_hashes[])"]
    B --> C["服务端拼出带 #1..#N 角标的 2x2/2x3 对比图"]
    C --> D["AI 同屏一次比对选出唯一 精选"]
    D --> E["submit_organize_result 合并归组并自动派生标签"]
```

### 8.2 GPS 离线逆地理编码（地点线索注入）
- 利用 `photo_metadata` 中已提取的 `latitude` / `longitude`，内置一份轻量的离线省市区及常用地标索引（百 KB 级，零外网依赖）。
- 在 `lanmesh_next_organize_batch` 派发媒体工单时自动附带 `location_hint`（如 `湖南·长沙·岳麓区`），让 AI 无需盲猜场景地点，显著提升标题准确度与按出行事件聚类的质量。

### 8.3 视频听觉维度补齐（离线语音转写 / 音轨摘要）
- 目前 `prepare_video_storyboard` 仅抽取画面帧，AI 处于“静音看视频”状态。
- 后续在视频视觉准备阶段可选挂载本地离线 ASR（如 Whisper / SenseVoice），提取带时间戳的口述摘要并随故事板一并交给 AI，同时写入全文与段落检索索引，实现“按视频里说过的话”精准检索。

### 8.4 Live Photo（实况照片）与 RAW+JPG 自动配对
- 自动识别“同目录 + 同主文件名 + 时长 ≤ 3 秒的伴生 `.mov`”以及相机 `RAW + JPG` 双格式文件。
- 在索引与发工单层将其折叠为配对资产：AI 仅需整理主图，伴生文件自动继承卡片与归属并在默认检索视图中折叠，避免 2 秒实况碎视频刷屏及重复消耗视觉 Token。

### 8.5 `lanmesh_search_kb` 多维结构化筛选
- 在已有 `media_type`、`burst_filter`、`collapse_bursts` 的基础上，新增：
  - `date_from` / `date_to`（直接过滤 `photo_metadata.taken_at`，解决文本日期格式不统一导致的漏召回）；
  - `person`（精确匹配注册人物或人物实体）；
  - `topic_id`（限定主题范围）。
- 实现“时间 + 人物 + 地点 + 精选”四维组合精准检索。

### 8.6 64-bit `dHash` 视觉指纹与桌面相册堆叠 UI
- **视觉指纹 `dHash`**：在缩略图管线顺手计算 64-bit 差异感知哈希写入 `photo_metadata.dhash`，补齐“跨目录、隔时重拍、微信/网盘二次压缩图”的聚类盲区。
- **桌面相册交互**：前端相册接入 `media_groups`，默认以堆叠卡片展示唯一 `精选` 帧（角标 `精选 ×N`），点开支持组内同屏对比、人工一键切换最佳帧，以及安全清理备选帧释放空间。

### 8.7 全链路实施路线总表

| 阶段 | 核心交付内容 | 状态 |
| :--- | :--- | :--- |
| **Phase 1** | `media_groups` / `media_group_members` 表、`submit` 组式提交与自动派生校验、历史 `优 -> 精选` 迁移 | **已完成** |
| **Phase 2** | `next_organize_batch` 拍摄时间排序与时间窗整组不拆包派发、`search_kb` 折叠筛选、`set_burst_primary` | **已完成** |
| **Phase 2.5** | `prepare_media_visual` 拼图对比卡（Contact Sheet）、`search_kb` 时间/人物/主题结构化筛选、Live Photo / RAW+JPG 配对 | **已完成** |
| **Phase 3** | 离线 GPS 逆地理编码、64-bit `dHash` 视觉聚类、桌面端相册连拍堆叠与清理 UI | **已完成** |
| **Phase 4** | 视频本地离线语音转写（ASR）与对话内容检索 | 规划中 |
