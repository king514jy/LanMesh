import { defineAsyncComponent } from "vue";
import type { AppThemeContract } from "../../contract/app_theme_contract";
import NatureThreePanelLayout from "./layouts/NatureThreePanelLayout.vue";
import NatureDragCapsule from "./components/NatureDragCapsule.vue";
import { natureT } from "./i18n";

export const DefaultNatureTheme: AppThemeContract = {
  id: "default_nature_green",
  get displayName() {
    return natureT("themeMeta.displayName");
  },
  get description() {
    return natureT("themeMeta.description");
  },
  rootComponent: NatureThreePanelLayout,
  capsuleComponent: NatureDragCapsule,
  mobileRootComponent: defineAsyncComponent(() => import("./mobile/NatureMobileLayout.vue")),
};
