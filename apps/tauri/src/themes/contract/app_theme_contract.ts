import type { Component } from "vue";
import type { AppFunctionContext } from "../../core/context/app_function_context";

/**
 * 全局自包含主题包契约标准接口
 * 主题拥有从屏幕根节点开始 100% 独立的视觉与布局构建权
 * 换一个主题，除了底层数据和核心框架，就是一套完全独立自主的 UI 交互实现
 */
export interface AppThemeContract {
  /** 主题唯一全局标识符 (如 "default_nature_green") */
  readonly id: string;

  /** 主题展示名称 (如 "自然草木绿") */
  readonly displayName: string;

  /** 主题设计说明与简介 */
  readonly description: string;

  /**
   * 根节点视窗构建器组件：
   * 框架将纯功能与数据上下文 (AppFunctionContext) 单向注入该组件，完全由主题包自主排版
   */
  readonly rootComponent: Component;

  /**
   * 桌面拖拽感应灵动胶囊纯 UI 构建器组件 (可选，若主题未实现则安全回退到默认主题胶囊)
   */
  readonly capsuleComponent?: Component;

  /**
   * 手机端 Web 视窗根节点构建器组件 (可选，若主题未实现则安全回退到默认主题 mobile 包)
   */
  readonly mobileRootComponent?: Component;

  /** 初始化主题私有设置与挂载生命周期 */
  init?(fn: AppFunctionContext): void | Promise<void>;
}
