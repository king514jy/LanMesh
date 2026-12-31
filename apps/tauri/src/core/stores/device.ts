import { defineStore } from "pinia";
import { ref, computed } from "vue";
import type { DeviceModel } from "../types";
import { t } from "../i18n";
import { ApiService } from "../services/api";
import { WsService } from "../services/ws";

function isBlacklistedIp(ip: string): boolean {
  if (!ip || ip === "127.0.0.1" || ip === "0.0.0.0" || ip.startsWith("127.")) return true;
  // 169.254.0.0/16 (APIPA link-local auto-ip)
  if (ip.startsWith("169.254.")) return true;
  // 198.18.0.0/15 (Clash / Mihomo / Sing-box TUN fake-ip)
  if (ip.startsWith("198.18.") || ip.startsWith("198.19.")) return true;
  // 100.64.0.0/10 (Tailscale / CGNAT RFC 6598: 100.64.0.0 - 100.127.255.255)
  if (ip.startsWith("100.")) {
    const parts = ip.split(".");
    const second = Number(parts[1]);
    if (second >= 64 && second <= 127) return true;
  }
  // 192.168.56.0/24 (VirtualBox default Host-Only network)
  if (ip.startsWith("192.168.56.")) return true;
  return false;
}

export function extractLanIp(node: any, fallback = "127.0.0.1"): string {
  if (!node) return fallback;
  let ip = (node.ip || "").trim();
  const candidates: string[] = Array.isArray(node.candidate_ips) ? node.candidate_ips : [];

  // 若当前 IP 是黑名单或虚拟/回环 IP，从 candidates 中优选真实物理 LAN IP
  if (isBlacklistedIp(ip)) {
    // 优先级 1: 192.168.x.x (主流家庭/办公局域网)
    const p192 = candidates.find((c: string) => c && c.startsWith("192.168.") && !isBlacklistedIp(c) && !c.includes(":"));
    if (p192) return p192;

    // 优先级 2: 10.x.x.x (企业标准局域网)
    const p10 = candidates.find((c: string) => c && c.startsWith("10.") && !isBlacklistedIp(c) && !c.includes(":"));
    if (p10) return p10;

    // 优先级 3: 任意非黑名单 IPv4
    const anyV4 = candidates.find((c: string) => c && !isBlacklistedIp(c) && !c.includes(":"));
    if (anyV4) return anyV4;

    return fallback;
  }

  return ip;
}

function stableDeviceIdentity(device: DeviceModel): string {
  const mac = (device.mac_address || "").trim().toLowerCase();
  if (mac && mac !== "00:00:00:00:00:00") {
    return `${mac}:${device.port}`;
  }
  return device.id;
}

export function sortPeersStably(list: DeviceModel[]): DeviceModel[] {
  const displayName = (d: DeviceModel) => (d.remark || d.name || "").trim();
  return [...list].sort((a, b) => {
    if (a.is_online !== b.is_online) return a.is_online ? -1 : 1;
    const nameCmp = displayName(a).localeCompare(displayName(b), undefined, {
      sensitivity: "base",
      numeric: true,
    });
    if (nameCmp !== 0) return nameCmp;
    const idKeyCmp = stableDeviceIdentity(a).localeCompare(stableDeviceIdentity(b));
    if (idKeyCmp !== 0) return idKeyCmp;
    return a.id.localeCompare(b.id);
  });
}

export const useDeviceStore = defineStore("device", () => {
  const localDevice = ref<DeviceModel>({
    id: "local",
    name: t("device.localDevice"),
    ip: "127.0.0.1",
    port: 16850,
    mac_address: "",
    is_local: true,
    is_online: true,
    endpoint: "http://127.0.0.1:16850",
    shared_count: 0,
    os_type: "windows",
  });

  const peers = ref<DeviceModel[]>([]);
  const selectedDeviceId = ref<string>("local");
  const isLoading = ref<boolean>(false);
  const candidateLanIps = ref<string[]>([]);

  const selectedDevice = computed(() => {
    if (selectedDeviceId.value === "local") {
      return localDevice.value;
    }
    return peers.value.find((p) => p.id === selectedDeviceId.value) || localDevice.value;
  });

  const allDevices = computed(() => [localDevice.value, ...peers.value]);

  function updateLocalPort(port: number) {
    localDevice.value.port = port;
    localDevice.value.endpoint = ApiService.getBaseUrl() || `http://127.0.0.1:${port}`;
  }

  async function fetchLocalStatus() {
    try {
      const data = await ApiService.fetchStatus();
      if (data) {
        const node = data.node || data;
        const port = node.port || data.port || localDevice.value.port || ApiService.getPort();
        
        // 优先提取真实物理局域网 IP（拒绝 127.0.0.1 环回地址）
        let lanIp = extractLanIp(node);
        if (!lanIp) {
          lanIp = extractLanIp(data);
        }

        // 双重保障：若依然未拿到局域网 IP，尝试查询 /api/v1/node 与 /api/v1/system/config
        if (!lanIp) {
          try {
            const nodeInfo = await ApiService.fetchNodeInfo();
            if (nodeInfo) {
              lanIp = extractLanIp(nodeInfo);
            }
          } catch (_) {}
        }
        if (!lanIp) {
          try {
            const sysConfig = await ApiService.fetchSystemConfigRaw();
            if (sysConfig) {
              lanIp = extractLanIp(sysConfig);
            }
          } catch (_) {}
        }

        const shareCount =
          node.capabilities?.storage_provider?.shares?.length ??
          (Array.isArray(node.shared_dirs) ? node.shared_dirs.length : undefined) ??
          data.shared_count ??
          localDevice.value.shared_count ??
          0;

        const rawCands: string[] = [
          ...(Array.isArray(node.candidate_ips) ? node.candidate_ips : []),
          ...(Array.isArray(data.candidate_ips) ? data.candidate_ips : []),
          ...(lanIp ? [lanIp] : []),
        ];
        const uniqueIps = Array.from(
          new Set(
            rawCands
              .map((c) => String(c || "").trim())
              .filter((c) => c && !isBlacklistedIp(c) && !c.includes(":"))
          )
        );
        uniqueIps.sort((a, b) => {
          const score = (ip: string) => (ip.startsWith("192.168.") ? 0 : ip.startsWith("10.") ? 1 : 2);
          return score(a) - score(b);
        });
        candidateLanIps.value = uniqueIps;

        localDevice.value = {
          id: node.node_id || node.id || data.node_id || "local",
          name: node.name || node.node_name || data.node_name || localDevice.value.name || t("device.localDevice"),
          ip: lanIp || localDevice.value.ip || "127.0.0.1",
          port,
          mac_address: node.mac_address || data.mac_address || localDevice.value.mac_address || "",
          is_local: true,
          is_online: true,
          endpoint: ApiService.getBaseUrl() || `http://127.0.0.1:${port}`,
          shared_count: shareCount,
          os_type: node.os || node.os_type || data.os_type || "windows",
        };
      }
    } catch (_) {}
  }

  async function fetchPeers() {
    isLoading.value = true;
    try {
      const list = await ApiService.fetchPeers();
      if (list !== null) {
        peers.value = sortPeersStably(list);
      }
    } finally {
      isLoading.value = false;
    }
  }

  async function rescanPeers() {
    isLoading.value = true;
    try {
      const list = await ApiService.rescanPeers();
      if (list !== null) {
        peers.value = sortPeersStably(list);
      }
    } finally {
      isLoading.value = false;
    }
  }

  async function selectDevice(device: DeviceModel) {
    selectedDeviceId.value = device.is_local ? "local" : device.id;
  }

  async function renameLocalDevice(newName: string): Promise<boolean> {
    const ok = await ApiService.renameLocalNode(newName);
    if (ok) {
      localDevice.value.name = newName;
    }
    return ok;
  }

  async function setPeerRemark(peerId: string, remark: string): Promise<boolean> {
    const ok = await ApiService.setPeerRemark(peerId, remark);
    if (ok) {
      const p = peers.value.find((x) => x.id === peerId);
      if (p) p.remark = remark;
      peers.value = sortPeersStably(peers.value);
    }
    return ok;
  }

  async function removePeer(peerId: string): Promise<boolean> {
    const ok = await ApiService.removePeer(peerId);
    if (ok) {
      peers.value = peers.value.filter((x) => x.id !== peerId);
      if (selectedDeviceId.value === peerId) {
        selectedDeviceId.value = "local";
      }
    }
    return ok;
  }

  async function connectPeer(ip: string, port?: number): Promise<boolean> {
    const ok = await ApiService.connectPeer(ip, port);
    if (ok) {
      await fetchPeers();
    }
    return ok;
  }

  async function pingDevice(device?: DeviceModel): Promise<number> {
    const target = device || selectedDevice.value;
    const t0 = performance.now();
    try {
      await ApiService.fetchStatus(target.endpoint);
      return Math.round(performance.now() - t0);
    } catch (e) {
      // 若原 endpoint 连接超时，顺便触发全网扫描尝试自愈寻找其新 IP
      void rescanPeers();
      throw e;
    }
  }

  let pollTimer: any = null;

  async function init() {
    await fetchLocalStatus();
    await fetchPeers();

    WsService.on("PeerDiscovered", () => {
      fetchPeers();
    });
    WsService.on("PeerLost", () => {
      fetchPeers();
    });
    WsService.on("NodeDiscovered", () => {
      fetchPeers();
    });
    WsService.on("NodeOffline", () => {
      fetchPeers();
    });

    // 定期 15 秒轻量同步设备心跳状态，确保主界面与快传小窗状态实时精确对齐
    if (!pollTimer) {
      pollTimer = setInterval(() => {
        fetchPeers();
      }, 15000);
    }
  }

  return {
    localDevice,
    peers,
    candidateLanIps,
    selectedDeviceId,
    selectedDevice,
    allDevices,
    isLoading,
    updateLocalPort,
    fetchLocalStatus,
    fetchPeers,
    rescanPeers,
    selectDevice,
    connectPeer,
    pingDevice,
    renameLocalDevice,
    setPeerRemark,
    removePeer,
    init,
  };
});
