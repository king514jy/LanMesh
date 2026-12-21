import { ApiService } from "./api";

type EventHandler = (payload: any) => void;

export class WsService {
  private static ws: WebSocket | null = null;
  private static reconnectTimer: number | null = null;
  private static listeners: Map<string, Set<EventHandler>> = new Map();
  private static isConnected = false;

  public static init(_port = 16850) {
    this.connect();
  }

  public static getIsConnected(): boolean {
    return this.isConnected;
  }

  public static on(eventType: string, handler: EventHandler) {
    if (!this.listeners.has(eventType)) {
      this.listeners.set(eventType, new Set());
    }
    this.listeners.get(eventType)?.add(handler);
  }

  public static off(eventType: string, handler: EventHandler) {
    this.listeners.get(eventType)?.delete(handler);
  }

  public static emit(eventType: string, payload: any) {
    const handlers = this.listeners.get(eventType);
    if (handlers) {
      for (const fn of handlers) {
        try {
          fn(payload);
        } catch (e) {
          console.error(`Ws handler error for event ${eventType}:`, e);
        }
      }
    }
  }

  private static connect() {
    if (this.ws && (this.ws.readyState === WebSocket.OPEN || this.ws.readyState === WebSocket.CONNECTING)) {
      return;
    }

    try {
      const wsBase = ApiService.getBaseUrl().replace(/^http/i, "ws");
      const url = `${wsBase}/api/v1/ws`;
      this.ws = new WebSocket(url);

      this.ws.onopen = () => {
        this.isConnected = true;
        this.emit("connection_change", { connected: true });
        if (this.reconnectTimer) {
          clearTimeout(this.reconnectTimer);
          this.reconnectTimer = null;
        }
      };

      this.ws.onmessage = (event) => {
        try {
          const data = JSON.parse(event.data);
          if (data && data.type) {
            this.emit(data.type, data.payload ?? data);
          }
        } catch (_) {}
      };

      this.ws.onclose = () => {
        this.isConnected = false;
        this.emit("connection_change", { connected: false });
        this.scheduleReconnect();
      };

      this.ws.onerror = () => {
        this.isConnected = false;
        this.ws?.close();
      };
    } catch (_) {
      this.scheduleReconnect();
    }
  }

  private static scheduleReconnect() {
    if (this.reconnectTimer) return;
    this.reconnectTimer = window.setTimeout(() => {
      this.reconnectTimer = null;
      this.connect();
    }, 4000);
  }
}
