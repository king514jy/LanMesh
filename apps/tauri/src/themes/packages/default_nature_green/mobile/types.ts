export interface MobileUploadTask {
  id: string;
  name: string;
  size: number;
  sent: number;
  progress: number;
  speed: number;
  targetLabel: string;
  status: "uploading" | "done" | "error";
  error?: string;
}
