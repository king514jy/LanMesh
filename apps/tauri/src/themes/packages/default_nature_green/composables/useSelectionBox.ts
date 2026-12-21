import { ref, computed, onMounted, onUnmounted, type Ref } from "vue";
import { isModKey } from "../../../../core/utils/platform";

interface UseSelectionBoxOptions {
  containerRef: Ref<HTMLElement | null>;
  getSelectedPaths: () => Set<string>;
  onSelectionChange: (paths: Set<string>) => void;
  clearSelection: () => void;
  threshold?: number; // 触发拖拽框选的像素阈值，默认 5px
}

export function useSelectionBox(options: UseSelectionBoxOptions) {
  const { containerRef, getSelectedPaths, onSelectionChange, clearSelection, threshold = 5 } = options;

  const isSelecting = ref(false);
  const startX = ref(0);
  const startY = ref(0);
  const currentX = ref(0);
  const currentY = ref(0);

  // 记录开始框选时的初始状态
  let baseSelection = new Set<string>();
  let isCtrlActive = false;
  let isDraggingCandidate = false;
  let autoScrollRafId: number | null = null;
  let autoScrollSpeed = 0;

  const boxRect = computed(() => {
    const left = Math.min(startX.value, currentX.value);
    const top = Math.min(startY.value, currentY.value);
    const width = Math.abs(currentX.value - startX.value);
    const height = Math.abs(currentY.value - startY.value);
    return { left, top, width, height, right: left + width, bottom: top + height };
  });

  const boxStyle = computed(() => {
    const r = boxRect.value;
    return {
      left: `${r.left}px`,
      top: `${r.top}px`,
      width: `${r.width}px`,
      height: `${r.height}px`,
    };
  });

  // 边缘自动滚动处理
  function checkAutoScroll(mouseClientY: number) {
    const container = containerRef.value;
    if (!container) return;

    const rect = container.getBoundingClientRect();
    const edgeMargin = 45;
    const maxSpeed = 16;

    if (mouseClientY < rect.top + edgeMargin) {
      const distance = Math.max(0, rect.top + edgeMargin - mouseClientY);
      autoScrollSpeed = -Math.min(maxSpeed, Math.max(2, Math.round((distance / edgeMargin) * maxSpeed)));
    } else if (mouseClientY > rect.bottom - edgeMargin) {
      const distance = Math.max(0, mouseClientY - (rect.bottom - edgeMargin));
      autoScrollSpeed = Math.min(maxSpeed, Math.max(2, Math.round((distance / edgeMargin) * maxSpeed)));
    } else {
      autoScrollSpeed = 0;
    }

    if (autoScrollSpeed !== 0 && autoScrollRafId === null) {
      startAutoScrollLoop();
    }
  }

  function startAutoScrollLoop() {
    function step() {
      if (!isSelecting.value || autoScrollSpeed === 0) {
        if (autoScrollRafId !== null) {
          cancelAnimationFrame(autoScrollRafId);
          autoScrollRafId = null;
        }
        return;
      }

      const container = containerRef.value;
      if (container) {
        const prevTop = container.scrollTop;
        container.scrollTop += autoScrollSpeed;
        if (container.scrollTop !== prevTop) {
          // 容器滚动后卡片位置发生变动，重新执行重叠检测
          updateIntersection();
        }
      }

      autoScrollRafId = requestAnimationFrame(step);
    }
    autoScrollRafId = requestAnimationFrame(step);
  }

  function stopAutoScroll() {
    if (autoScrollRafId !== null) {
      cancelAnimationFrame(autoScrollRafId);
      autoScrollRafId = null;
    }
    autoScrollSpeed = 0;
  }

  // 碰撞检测：更新选中状态
  function updateIntersection() {
    const container = containerRef.value;
    if (!container) return;

    const r = boxRect.value;
    const itemEls = container.querySelectorAll<HTMLElement>("[data-selectable-path]");
    const intersectedPaths = new Set<string>();

    for (let i = 0; i < itemEls.length; i++) {
      const el = itemEls[i];
      const path = el.getAttribute("data-selectable-path");
      if (!path) continue;

      const itemRect = el.getBoundingClientRect();
      const isIntersect = !(
        r.right < itemRect.left ||
        r.left > itemRect.right ||
        r.bottom < itemRect.top ||
        r.top > itemRect.bottom
      );

      if (isIntersect) {
        intersectedPaths.add(path);
      }
    }

    if (isCtrlActive) {
      // 携带 Ctrl / Cmd 键：在初始集合上进行反选/追加
      const updated = new Set(baseSelection);
      for (const p of intersectedPaths) {
        if (baseSelection.has(p)) {
          updated.delete(p);
        } else {
          updated.add(p);
        }
      }
      onSelectionChange(updated);
    } else {
      // 普通框选：选中的就是框内的项
      onSelectionChange(intersectedPaths);
    }
  }

  function handleMouseDown(e: MouseEvent) {
    // 仅响应鼠标主键 (左键)
    if (e.button !== 0) return;

    const container = containerRef.value;
    if (!container) return;

    const target = e.target as HTMLElement | null;
    if (!target) return;

    // 1. 如果点击了按钮、链接、输入框、右键菜单、复选框等交互部件，忽略
    if (
      target.closest(
        "button, a, input, textarea, select, .p-checkbox, .p-button, .p-contextmenu, .p-tooltip, [role='button']"
      )
    ) {
      return;
    }

    // 2. 如果点击了具体的卡片/行（具有 data-selectable-path），忽略（交给卡片本身的单击/双击/拖拽逻辑）
    if (target.closest("[data-selectable-path]")) {
      return;
    }

    // 3. 避免点击在原生垂直滚动条滑块区域（通常在容器右侧约 18px 范围内）
    const rect = container.getBoundingClientRect();
    if (e.clientX >= rect.right - 18) {
      return;
    }

    // 记录初始位置与状态
    isDraggingCandidate = true;
    startX.value = e.clientX;
    startY.value = e.clientY;
    currentX.value = e.clientX;
    currentY.value = e.clientY;
    isCtrlActive = isModKey(e);

    const currentSelected = getSelectedPaths();
    if (isCtrlActive) {
      baseSelection = new Set(currentSelected);
    } else {
      baseSelection = new Set();
    }

    window.addEventListener("mousemove", handleMouseMove, { passive: false });
    window.addEventListener("mouseup", handleMouseUp);
  }

  function handleMouseMove(e: MouseEvent) {
    if (!isDraggingCandidate && !isSelecting.value) return;

    const dx = e.clientX - startX.value;
    const dy = e.clientY - startY.value;
    const distSq = dx * dx + dy * dy;

    // 移动超过阈值才正式进入框选
    if (!isSelecting.value) {
      if (distSq >= threshold * threshold) {
        isSelecting.value = true;
        // 阻止文字选中与拖拽幽灵
        e.preventDefault();
      } else {
        return;
      }
    }

    currentX.value = e.clientX;
    currentY.value = e.clientY;

    // 检查边缘自动滚动
    checkAutoScroll(e.clientY);

    // 计算框选碰撞
    updateIntersection();
  }

  function handleMouseUp(e: MouseEvent) {
    window.removeEventListener("mousemove", handleMouseMove);
    window.removeEventListener("mouseup", handleMouseUp);
    stopAutoScroll();

    if (!isSelecting.value && isDraggingCandidate) {
      // 用户只是普通点击了空白处（未达到拖拽阈值），根据系统习惯清空选择
      if (!isModKey(e)) {
        clearSelection();
      }
    }

    isDraggingCandidate = false;
    isSelecting.value = false;
  }

  onMounted(() => {
    const container = containerRef.value;
    if (container) {
      container.addEventListener("mousedown", handleMouseDown);
    }
  });

  onUnmounted(() => {
    const container = containerRef.value;
    if (container) {
      container.removeEventListener("mousedown", handleMouseDown);
    }
    stopAutoScroll();
    window.removeEventListener("mousemove", handleMouseMove);
    window.removeEventListener("mouseup", handleMouseUp);
  });

  return {
    isSelecting,
    boxStyle,
  };
}
