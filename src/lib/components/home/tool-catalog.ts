import * as m from "$lib/paraglide/messages";

export function getCategories() {
  return [
    m.home_category_all(),
    m.home_category_edit(),
    m.home_category_convert(),
    m.home_category_create(),
    m.home_category_ai(),
  ] as const;
}


export function getToolDefinitions() {
  return [
    { title: m.home_tool_compress_title(), category: m.home_category_edit(), image: "/img/icon/card/compress.svg", color: "lavender", route: "/compress" },
    { title: m.home_tool_remove_bg_title(), category: m.home_category_edit(), image: "/img/icon/card/removeBg.svg", color: "peach", route: "/remove-bg" },
    { title: m.home_tool_convert_title(), category: m.home_category_convert(), image: "/img/icon/card/convert.svg", color: "blue", route: "/convert" },
    { title: m.home_tool_thumbnail_title(), category: m.home_category_create(), image: "/img/icon/card/thumbnail.svg", color: "pink", route: "/thumbnail" },
    { title: m.home_tool_enhance_title(), category: m.home_category_ai(), image: "/img/icon/card/echanced.svg", color: "green", route: "/enhance" },
    { title: m.home_tool_erase_title(), category: m.home_category_ai(), image: "/img/icon/card/removeObject.svg", color: "yellow", route: "/remove-object" },
  ] as const;
}

export type ToolDefinition = ReturnType<typeof getToolDefinitions>[number];
