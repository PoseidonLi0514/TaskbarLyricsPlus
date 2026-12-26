# 天气组件后期升级规划：完整雷达图层与进阶能力

本文档记录 `TaskbarLyrics` 天气组件在**第一版（任务栏轮换 + 鼠标滚轮切换 + 实况/24h 曲线浮层）**之后的完整图层与进阶升级方案，沿用项目现有的**零 API Key、原生 WinHTTP + `cpui` CPU 合成、无 WebView2** 架构路线。

---

## 1. 升级目标总览

对照完整天气浮层形态（含雷达底图、降水回波叠加、缩放/播放控制与灾害预警），后续按以下 4 个层次逐步演进：

1. **卫星/矢量底图 + 离线地理标注图层**（还原“山脉地形底图 + 地名/国界标注”效果）
2. **降水雷达回波动画图层**（支持时间轴播放、缩放控制与覆盖稀疏时的优雅降级）
3. **全球天气预警与空气质量（AQI）**（任务栏角标或浮层横幅提示）
4. **多日预报与多城市快速切换**（7~10 天趋势与收藏城市列表）

---

## 2. 完整雷达图层技术方案

### 2.1 图层合成架构（纯 `cpui` 内存合成，零 WebView2）

浮层底部雷达预览区域（约 `360 × 150` 逻辑像素）按以下三层从下到上离屏合成为一张 RGBA 位图后交给 `Frame::pixels_scaled` 绘制：

1. **Layer 1 — 底图瓦片层（Base Map）**
   - **首选（卫星地形风格）**：NASA GIBS `BlueMarble_ShadedRelief_Bathymetry`
     ```
     https://gibs.earthdata.nasa.gov/wmts/epsg3857/best/BlueMarble_ShadedRelief_Bathymetry/default/GoogleMapsCompatible_Level8/{z}/{y}/{x}.jpeg
     ```
     - 免 Key、支持 `z = 0..8`，呈深绿/棕色自然地形质感，视觉效果接近 WidBar Weather 雷达底图。
     - 注意：WMTS 路径顺序为 `{z}/{y}/{x}`（行 `y` 在前，列 `x` 在后），与常见 XYZ 瓦片相反。
   - **备选（浅/深色极简矢量风格）**：CartoDB Basemaps
     ```
     https://a.basemaps.cartocdn.com/light_all/{z}/{x}/{y}.png
     https://a.basemaps.cartocdn.com/dark_all/{z}/{x}/{y}.png
     ```
     - 免 Key，原生自带地名标注，无需离线地名包，但非卫星地形风格。

2. **Layer 2 — 降水雷达回波瓦片层（Radar Overlay）**
   - **主源：LibreWXR（支持过去 2 小时 ~ 未来 1 小时预测）**
     - 目录接口：`https://api.librewxr.net/public/weather-maps.json`
     - 按返回帧列表拉取对应缩放级别瓦片（透明 PNG），使用 `BitmapDecoder` 解码时需将 `BitmapAlphaMode` 设为 `Premultiplied` 或 `Straight`（不能使用 `src/art.rs` 封面解码所用的 `Ignore`）。
   - **兜底源：RainViewer（过去 2 小时实况）**
     - 目录接口：`https://api.rainviewer.com/public/weather-maps.json`
     - 瓦片格式：`{host}{path}/256/{z}/{x}/{y}/2/1_1.png`
     - 限制：RainViewer 自 2026 年起免费层移除了 `nowcast` 未来预测帧，且限制最大缩放 `z <= 7`、限流 `100 req/min/IP`。
   - **暂不引入**：NOAA GFS 0.25° GRIB2（`nomads.ncep.noaa.gov`）未来 2~5 小时降水预报需在客户端实现 GRIB2 二进制解码与气象格点插值，依赖重且收益低，不适合本项目的轻量单文件定位。

3. **Layer 3 — 离线地名与国界标注层（Labels & Borders，仅搭配 NASA GIBS 时需要）**
   - 数据源：Natural Earth 公共领域数据（按项目体积预算精简裁剪）：
     - 精简城市表（如全球主要城市 + 中国地级市，含中文译名与人口权重，gzip 压缩后可控制在 ~150KB 内）
     - 简化国界/海岸线折线数据（可选）
   - 渲染策略：按当前视口 Web Mercator 投影坐标 `(x, y)` 将可见城市按人口/等级降序布局，做简单包围盒碰撞检测避免文字重叠，用 `cpui` 绘制小圆点 + 描边/阴影地名标签。

### 2.2 交互与网络优化设计

- **严格懒加载**：后台定时天气刷新**绝不**拉取地图或雷达瓦片；仅在用户点击打开天气浮层时触发当前坐标对应的底图 + 雷达瓦片拉取。
- **瓦片缓存**：
  - 底图瓦片按 `(source, z, x, y)` 持久化磁盘缓存（有效期 30 天，LRU 上限 64 张）。
  - 雷达帧索引与回波瓦片仅内存缓存（有效期 10 分钟）。
- **缩放与播放**：
  - 浮层雷达区右侧提供 `+` / `-` 缩放按钮（限制 `z = 5..7` 避免超出免费瓦片上限）与当前帧时间角标；支持点击播放/暂停近 2 小时回波动画。
- **中国大陆覆盖稀疏降级**：
  - 开源全球雷达源在中国大陆局部区域可能无回波或延迟较大；无回波时正常展示底图 + 周边地名 + 当前位置圆点，并提供角标提示，点击可跳转浏览器查看完整在线雷达。

---

## 3. 天气预警与空气质量（AQI）升级

| 模块 | 公开数据源 | 说明 |
| :--- | :--- | :--- |
| 全球天气预警 | `https://api.librewxr.net/v2/alerts?lat={lat:.3}&lon={lon:.3}` | 免 Key，`Accept: application/json`，CC BY 4.0；有生效预警时在浮层顶部展示可展开的预警横幅 |
| 美国天气预警（可选优先） | `https://api.weather.gov/alerts/active?point={lat},{lon}` | 经纬度落入美国区域包围盒时优先使用，`Accept: application/geo+json` |
| 空气质量（AQI / PM2.5） | `https://air-quality-api.open-meteo.com/v1/air-quality?...&current=us_aqi,pm2_5` | 与主数据源同厂免 Key，可在浮层副标题追加 `AQI` 徽章 |

---

## 4. 进阶预报与多城市管理

1. **7~10 天多日预报**：在完整预报请求中将 `forecast_days` 从 `1` 提升至 `7` 或 `10`，浮层新增可折叠或可滚动的「未来 7 天」列表（星期、天气图标、降水概率、温度区间彩条）。
2. **多城市收藏与轻量刷新**：
   - 参考双粒度请求设计：收藏城市列表仅用轻量请求（`current=temperature_2m,weather_code,is_day&daily=temperature_2m_max,temperature_2m_min&forecast_days=1`）刷新概览；选中为主城市或展开浮层时再拉完整预报。
   - 支持在任务栏滚轮循环：`歌词 -> 当前位置天气 -> 收藏城市天气`。

---

## 5. `src/net.rs` 白名单与合规署名清单

启用上述进阶能力时，需在 `src/net.rs` 域名白名单中按需放行对应域名，并在设置页「关于」区域补充署名：

- 雷达与预警：`api.librewxr.net` / `api.rainviewer.com` / `tilecache.rainviewer.com` / `api.weather.gov`
- 底图瓦片：`gibs.earthdata.nasa.gov` / `a.basemaps.cartocdn.com`
- 空气质量：`air-quality-api.open-meteo.com`
- 署名要求：Open-Meteo (CC BY 4.0)、LibreWXR (CC BY 4.0) / RainViewer、NASA GIBS / Natural Earth (Public Domain) 或 CARTO / OpenStreetMap。
