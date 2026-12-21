import { createApp } from "vue";
import PrimeVue from "primevue/config";
import ToastService from "primevue/toastservice";
import ConfirmationService from "primevue/confirmationservice";
import Tooltip from "primevue/tooltip";
import { createPinia } from "pinia";
import App from "./App.vue";
import { NatureGreenPreset } from "./themes/packages/default_nature_green/tokens";
import "./style.css";
import "primeicons/primeicons.css";

const app = createApp(App);

// 全局屏蔽 WebView / 浏览器原生右键菜单，防止弹出默认的“检查 / 刷新 / 返回”等浏览器菜单
window.addEventListener("contextmenu", (e) => {
  e.preventDefault();
});

app.use(createPinia());
app.use(PrimeVue, {
  theme: {
    preset: NatureGreenPreset,
    options: {
      darkModeSelector: ".dark",
      cssLayer: false,
    },
  },
});
app.use(ToastService);
app.use(ConfirmationService);
app.directive("tooltip", Tooltip);

app.mount("#app");
