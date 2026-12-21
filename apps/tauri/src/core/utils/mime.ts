export function getFileTypeInfo(fileName: string, mimeType?: string) {
  const ext = fileName.split(".").pop()?.toLowerCase() || "";
  const mime = mimeType?.toLowerCase() || "";

  // 专业设计类文件专属分类 (优先于常规 image 识别)
  if (["psd", "psb"].includes(ext)) {
    return {
      category: "psd",
      icon: "pi pi-image",
      color: "text-sky-500",
      bgColor: "bg-sky-500/10",
      isMedia: false,
    };
  }

  if (["ai", "ait"].includes(ext)) {
    return {
      category: "ai",
      icon: "pi pi-palette",
      color: "text-amber-500",
      bgColor: "bg-amber-500/10",
      isMedia: false,
    };
  }

  if (["cdr", "cdt"].includes(ext)) {
    return {
      category: "cdr",
      icon: "pi pi-palette",
      color: "text-emerald-500",
      bgColor: "bg-emerald-500/10",
      isMedia: false,
    };
  }

  if (["dwg", "dxf", "dwt", "dws"].includes(ext)) {
    return {
      category: "cad",
      icon: "pi pi-compass",
      color: "text-rose-500",
      bgColor: "bg-rose-500/10",
      isMedia: false,
    };
  }

  // 专业相机原生 RAW 摄影格式 (优先于常规图片分类)
  if (["cr2", "cr3", "nef", "arw", "dng", "raf", "rw2", "pef", "orf", "raw"].includes(ext)) {
    return {
      category: "rawphoto",
      icon: "pi pi-camera",
      color: "text-amber-500",
      bgColor: "bg-amber-500/10",
      isMedia: true,
    };
  }

  // 种子与磁力下载任务文件
  if (["torrent"].includes(ext)) {
    return {
      category: "torrent",
      icon: "pi pi-download",
      color: "text-teal-500",
      bgColor: "bg-teal-500/10",
      isMedia: false,
    };
  }

  // 安全证书与密匙凭据
  if (["pem", "crt", "cer", "key", "pfx", "p12", "der", "csr", "pub"].includes(ext)) {
    return {
      category: "certificate",
      icon: "pi pi-shield",
      color: "text-emerald-500",
      bgColor: "bg-emerald-500/10",
      isMedia: false,
    };
  }

  if (mime.startsWith("image/") || ["jpg", "jpeg", "png", "gif", "webp", "bmp", "svg", "ico"].includes(ext)) {
    return {
      category: "image",
      icon: "pi pi-image",
      color: "text-emerald-500",
      bgColor: "bg-emerald-500/10",
      isMedia: true,
    };
  }

  // 源码与配置文件专属分类 (优先于常规通用 mime 识别，防止 .d.ts / .ts / .json 等被误判为视频)
  if (
    fileName.toLowerCase().endsWith(".d.ts") ||
    fileName.toLowerCase().endsWith(".d.mts") ||
    fileName.toLowerCase().endsWith(".d.cts") ||
    [
      "rs", "dart", "js", "ts", "jsx", "tsx", "vue", "py", "c", "cpp", "h", "hpp",
      "java", "go", "json", "yaml", "yml", "toml", "xml", "html", "css", "scss", "less",
      "php", "rb", "swift", "kt", "lua", "wasm"
    ].includes(ext)
  ) {
    return {
      category: "code",
      icon: "pi pi-code",
      color: "text-indigo-500",
      bgColor: "bg-indigo-500/10",
      isMedia: false,
    };
  }

  if (mime.startsWith("video/") || ["mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "m4v", "rmvb", "3gp"].includes(ext)) {
    return {
      category: "video",
      icon: "pi pi-video",
      color: "text-blue-500",
      bgColor: "bg-blue-500/10",
      isMedia: true,
    };
  }

  if (mime.startsWith("audio/") || ["mp3", "flac", "wav", "aac", "ogg", "m4a", "ape", "wma", "alac", "mid", "midi"].includes(ext)) {
    return {
      category: "audio",
      icon: "pi pi-volume-up",
      color: "text-purple-500",
      bgColor: "bg-purple-500/10",
      isMedia: true,
    };
  }

  // 虚拟光盘与系统安装镜像
  if (["iso", "img", "dmg", "vhd", "vhdx", "qcow2", "bin", "cue", "mdf", "nrg", "toast"].includes(ext)) {
    return {
      category: "disk",
      icon: "pi pi-circle",
      color: "text-cyan-500",
      bgColor: "bg-cyan-500/10",
      isMedia: false,
    };
  }

  // 3D 建模与打印工程
  if (["obj", "stl", "fbx", "blend", "step", "stp", "iges", "igs", "gcode", "3ds", "dae", "ply", "glb", "gltf"].includes(ext)) {
    return {
      category: "model3d",
      icon: "pi pi-box",
      color: "text-emerald-500",
      bgColor: "bg-emerald-500/10",
      isMedia: false,
    };
  }

  // 视频后期剪辑工程
  if (["prproj", "aep", "drp", "fcpx", "veg", "fcp", "motn", "cproj"].includes(ext)) {
    return {
      category: "videoproj",
      icon: "pi pi-video",
      color: "text-rose-500",
      bgColor: "bg-rose-500/10",
      isMedia: false,
    };
  }

  // 电子书与漫画阅读
  if (["epub", "mobi", "azw", "azw3", "cbr", "cbz", "fb2", "ibooks"].includes(ext)) {
    return {
      category: "ebook",
      icon: "pi pi-book",
      color: "text-amber-500",
      bgColor: "bg-amber-500/10",
      isMedia: false,
    };
  }

  // 字体字模资产
  if (["ttf", "otf", "woff", "woff2", "eot", "fon", "ttc"].includes(ext)) {
    return {
      category: "font",
      icon: "pi pi-pencil",
      color: "text-violet-500",
      bgColor: "bg-violet-500/10",
      isMedia: false,
    };
  }

  if (["zip", "rar", "7z", "tar", "gz", "bz2", "xz"].includes(ext)) {
    return {
      category: "archive",
      icon: "pi pi-box",
      color: "text-amber-500",
      bgColor: "bg-amber-500/10",
      isMedia: false,
    };
  }

  if (["exe", "msi", "bat", "cmd", "sh", "app", "bin", "apk", "com", "vbs", "ps1"].includes(ext)) {
    return {
      category: "executable",
      icon: "pi pi-cog",
      color: "text-emerald-500",
      bgColor: "bg-emerald-500/10",
      isMedia: false,
    };
  }

  if (["pdf"].includes(ext)) {
    return {
      category: "pdf",
      icon: "pi pi-file-pdf",
      color: "text-rose-500",
      bgColor: "bg-rose-500/10",
      isMedia: false,
    };
  }

  if (["doc", "docx", "dot", "dotx", "rtf", "odt", "wps"].includes(ext)) {
    return {
      category: "word",
      icon: "pi pi-file-word",
      color: "text-blue-600",
      bgColor: "bg-blue-600/10",
      isMedia: false,
    };
  }

  if (["xls", "xlsx", "xlsm", "xlt", "xltx", "csv", "et"].includes(ext)) {
    return {
      category: "excel",
      icon: "pi pi-file-excel",
      color: "text-emerald-600",
      bgColor: "bg-emerald-600/10",
      isMedia: false,
    };
  }

  if (["txt", "md", "log", "ini", "conf"].includes(ext)) {
    return {
      category: "document",
      icon: "pi pi-file-edit",
      color: "text-slate-500",
      bgColor: "bg-slate-500/10",
      isMedia: false,
    };
  }

  if (["ppt", "pptx", "pot", "potx", "pps", "ppsx", "dps", "odp", "key"].includes(ext)) {
    return {
      category: "presentation",
      icon: "pi pi-chart-pie",
      color: "text-orange-500",
      bgColor: "bg-orange-500/10",
      isMedia: false,
    };
  }

  if ([
    "db", "sqlite", "sqlite3", "sql", "db3", "s3db", "mdb", "accdb", "rdb", "ibd", "frm", "myd", "myi"
  ].includes(ext)) {
    return {
      category: "database",
      icon: "pi pi-database",
      color: "text-amber-600",
      bgColor: "bg-amber-600/10",
      isMedia: false,
    };
  }

  if ([
    "rs", "dart", "js", "ts", "jsx", "tsx", "vue", "py", "c", "cpp", "h", "hpp",
    "java", "go", "json", "yaml", "yml", "toml", "xml", "html", "css", "scss", "less",
    "php", "rb", "swift", "kt", "lua", "wasm"
  ].includes(ext)) {
    return {
      category: "code",
      icon: "pi pi-code",
      color: "text-indigo-500",
      bgColor: "bg-indigo-500/10",
      isMedia: false,
    };
  }

  return {
    category: "generic",
    icon: "pi pi-file",
    color: "text-slate-400 dark:text-slate-500",
    bgColor: "bg-slate-100 dark:bg-slate-800",
    isMedia: false,
  };
}

export function isAudioFile(fileName: string, mimeType?: string): boolean {
  const ext = fileName.split(".").pop()?.toLowerCase() || "";
  const mime = mimeType?.toLowerCase() || "";
  return mime.startsWith("audio/") || ["mp3", "flac", "wav", "aac", "ogg", "m4a", "ape", "wma", "alac", "mid", "midi"].includes(ext);
}

/**
 * 判定是否为相册核心照片文件（剔除 svg / ico / psd / ai / cdr / dwg 等开发设计工程与图标文件）
 */
export function isPhotoFile(fileName: string, mimeType?: string): boolean {
  const ext = fileName.split(".").pop()?.toLowerCase() || "";
  const mime = mimeType?.toLowerCase() || "";
  if (["svg", "ico", "psd", "psb", "ai", "ait", "cdr", "cdt", "dwg", "dxf", "dwt", "dws"].includes(ext)) {
    return false;
  }
  if (["cr2", "cr3", "nef", "arw", "dng", "raf", "rw2", "pef", "orf", "raw"].includes(ext)) {
    return true;
  }
  if (["jpg", "jpeg", "png", "webp", "gif", "bmp", "avif", "heic", "heif", "jfif", "tiff", "tif"].includes(ext)) {
    return true;
  }
  if (mime.startsWith("image/") && !mime.includes("svg") && !mime.includes("icon") && !mime.includes("vnd.adobe.photoshop")) {
    return true;
  }
  return false;
}

/**
 * 判定是否为视频媒体文件（相册内常混排手机拍摄的短视频 / LivePhoto）
 */
export function isVideoFile(fileName: string, mimeType?: string): boolean {
  const lower = fileName.toLowerCase();
  const ext = lower.split(".").pop() || "";
  const mime = mimeType?.toLowerCase() || "";

  // 1. 严格排除：TypeScript 声明文件与常见代码、配置、纯文本文档绝不作为视频
  if (
    lower.endsWith(".d.ts") ||
    lower.endsWith(".d.mts") ||
    lower.endsWith(".d.cts") ||
    [
      "js", "ts", "jsx", "tsx", "vue", "py", "rs", "dart", "c", "cpp", "h", "hpp",
      "java", "go", "json", "yaml", "yml", "toml", "xml", "html", "css", "scss", "less",
      "php", "rb", "swift", "kt", "lua", "wasm", "md", "txt", "log", "sql"
    ].includes(ext)
  ) {
    return false;
  }

  // 2. 视频专属后缀
  if (["mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "m4v", "rmvb", "3gp"].includes(ext)) {
    return true;
  }

  // 3. MIME 匹配（剔除容易误伤 TS 的 video/mp2t）
  return mime.startsWith("video/") && mime !== "video/mp2t";
}

/**
 * 判定是否为相册可展示的视觉媒体项（照片 + 伴生视频）
 */
export function isAlbumMediaFile(fileName: string, mimeType?: string): boolean {
  return isPhotoFile(fileName, mimeType) || isVideoFile(fileName, mimeType);
}


