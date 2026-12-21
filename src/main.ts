import { createApp } from "vue";
import App from "./App.vue";
import { api, hasTauriRuntime } from "./api/tauri";
import "./styles/tokens.css";
import "./styles/base.css";
import "./styles/reka.css";

const app = createApp(App);
if (hasTauriRuntime()) {
  // Do not pass the event, error, component, stack, or rejected value to IPC.
  const signal = (kind: "vue" | "script" | "promise") => void api.recordUiFault(kind).catch(() => {});
  app.config.errorHandler = () => signal("vue");
  window.addEventListener("error", () => signal("script"));
  window.addEventListener("unhandledrejection", () => signal("promise"));
}
app.mount("#app");
