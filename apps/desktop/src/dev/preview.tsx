// 浏览器冒烟入口：先装模拟后端，再挂载正式界面。只由 scripts/preview.mjs 打包。
import "./mock.ts";
import "../main.tsx";
