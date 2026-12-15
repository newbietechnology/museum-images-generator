export const categories = ["Semua", "Edit", "Konversi", "Buat", "AI"] as const;

export const toolDefinitions = [
  { title: "Kompres Gambar", category: "Edit", image: "/img/icon/card/compress.svg", color: "lavender", route: "/compress" },
  { title: "Hapus Latar Belakang", category: "Edit", image: "/img/icon/card/removeBg.svg", color: "peach", route: "/remove-bg" },
  { title: "Konversi Format", category: "Konversi", image: "/img/icon/card/convert.svg", color: "blue", route: "/convert" },
  { title: "Thumbnail Generator", category: "Buat", image: "/img/icon/card/thumbnail.svg", color: "pink", route: "/thumbnail" },
  { title: "Tingkatkan Gambar", category: "AI", image: "/img/icon/card/echanced.svg", color: "green", route: "/enhance" },
  { title: "Hapus Object", category: "AI", image: "/img/icon/card/removeObject.svg", color: "yellow", route: "/remove-object" },

] as const;

export type ToolDefinition = (typeof toolDefinitions)[number];
