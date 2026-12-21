import { useDeviceStore } from "../stores/device";
import { useExplorerStore } from "../stores/explorer";
import { useTaskStore } from "../stores/task";
import { useTransferStore } from "../stores/transfer";
import { useSystemStore } from "../stores/system";
import { useAiStore } from "../stores/ai";
import { useWindowStore } from "../stores/window";
import { useAudioStore } from "../stores/audio";
import { useMountStore } from "../stores/mount";
import { usePluginStore } from "../stores/plugin";
import { useKbStore } from "../stores/kb";
import { WsService } from "../services/ws";
import type { DeviceModel } from "../types";

export interface AppFunctionContext {
  devices: ReturnType<typeof useDeviceStore>;
  explorer: ReturnType<typeof useExplorerStore>;
  mounts: ReturnType<typeof useMountStore>;
  tasks: ReturnType<typeof useTaskStore>;
  transfers: ReturnType<typeof useTransferStore>;
  system: ReturnType<typeof useSystemStore>;
  ai: ReturnType<typeof useAiStore>;
  window: ReturnType<typeof useWindowStore>;
  audio: ReturnType<typeof useAudioStore>;
  plugin: ReturnType<typeof usePluginStore>;
  kb: ReturnType<typeof useKbStore>;
  ws: typeof WsService;
  refreshAll: () => Promise<void>;
  selectDeviceAndBrowse: (device: DeviceModel, targetDir?: string) => Promise<void>;
  selectMountAndBrowse: (mount: any, targetDir?: string) => Promise<void>;
}

export function createFunctionContext(): AppFunctionContext {
  const devices = useDeviceStore();
  const explorer = useExplorerStore();
  const mounts = useMountStore();
  const tasks = useTaskStore();
  const transfers = useTransferStore();
  const system = useSystemStore();
  const ai = useAiStore();
  const window = useWindowStore();
  const audio = useAudioStore();
  const plugin = usePluginStore();
  const kb = useKbStore();

  // 联动：当后台任务（如缩略图生成器/文件扫描）推进或完成时，静默刷新当前目录的文件缩略图与哈希
  tasks.onTaskProgressSync = () => {
    explorer.refreshSilently(devices.selectedDevice);
  };

  const refreshAll = async () => {
    await devices.fetchLocalStatus();
    await devices.fetchPeers();
    await mounts.loadMounts();
    await system.fetchConfig(devices.selectedDevice.endpoint);
    await plugin.fetchPlugins(devices.localDevice.endpoint);
    if (explorer.currentPath) {
      await explorer.browse(devices.selectedDevice, explorer.currentPath);
    } else {
      await explorer.loadShares(devices.selectedDevice);
    }
  };

  const selectDeviceAndBrowse = async (device: DeviceModel, targetDir?: string) => {
    explorer.activeMount = null;
    mounts.activeMount = null;
    await devices.selectDevice(device);
    await system.fetchConfig(device.endpoint);
    if (targetDir) {
      await explorer.browse(device, targetDir);
    } else {
      explorer.currentPath = "";
      await explorer.loadShares(device);
    }
  };

  const selectMountAndBrowse = async (mount: any, targetDir = "/") => {
    mounts.activeMount = mount;
    await explorer.browseMount(mount, targetDir);
  };

  return {
    devices,
    explorer,
    mounts,
    tasks,
    transfers,
    system,
    ai,
    window,
    audio,
    plugin,
    kb,
    ws: WsService,
    refreshAll,
    selectDeviceAndBrowse,
    selectMountAndBrowse,
  };
}
