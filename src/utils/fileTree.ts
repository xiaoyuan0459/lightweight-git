export interface FileTreeFolderNode<T> {
  kind: "folder";
  name: string;
  fullPath: string;
  children: FileTreeNode<T>[];
  fileCount: number;
  allItems: T[];
}

export interface FileTreeFileNode<T> {
  kind: "file";
  name: string;
  fullPath: string;
  parentFolder: string;
  item: T;
}

export type FileTreeNode<T> = FileTreeFolderNode<T> | FileTreeFileNode<T>;

export interface FlatTreeRow<T> {
  kind: "folder" | "file";
  key: string;
  depth: number;
  name: string;
  fullPath: string;
  parentFolder?: string;
  fileCount?: number;
  allItems?: T[];
  item?: T;
}

interface MutableFolder<T> {
  name: string;
  fullPath: string;
  subfolders: Map<string, MutableFolder<T>>;
  files: FileTreeFileNode<T>[];
}

function finalizeFolder<T>(folder: MutableFolder<T>, compactMiddle: boolean): FileTreeFolderNode<T> {
  const childFolders = Array.from(folder.subfolders.values())
    .map((sub) => finalizeFolder(sub, compactMiddle))
    .sort((a, b) => a.name.localeCompare(b.name));
  const files = [...folder.files].sort((a, b) => a.name.localeCompare(b.name));

  let name = folder.name;
  let fullPath = folder.fullPath;
  let children: FileTreeNode<T>[] = [...childFolders, ...files];

  if (compactMiddle) {
    while (children.length === 1 && children[0].kind === "folder") {
      const only = children[0];
      name = `${name}/${only.name}`;
      fullPath = only.fullPath;
      children = only.children;
    }
  }

  const allItems: T[] = [];
  for (const child of children) {
    if (child.kind === "folder") allItems.push(...child.allItems);
    else allItems.push(child.item);
  }

  return {
    kind: "folder",
    name,
    fullPath,
    children,
    fileCount: allItems.length,
    allItems,
  };
}

export function buildCompactFileTree<T>(
  items: T[],
  getPath: (item: T) => string,
  options?: { compactMiddle?: boolean; groupByFolder?: boolean },
): FileTreeNode<T>[] {
  const groupByFolder = options?.groupByFolder !== false;
  const compactMiddle = options?.compactMiddle !== false;

  if (!groupByFolder) {
    return items.map((item) => {
      const raw = getPath(item);
      const isDir = raw.endsWith("/");
      const clean = isDir ? raw.slice(0, -1) : raw;
      const slash = clean.lastIndexOf("/");
      const base = slash >= 0 ? clean.slice(slash + 1) : clean;
      return {
        kind: "file",
        name: isDir ? `${base}/` : base,
        fullPath: raw,
        parentFolder: slash > 0 ? clean.slice(0, slash) : "",
        item,
      };
    });
  }

  const root: MutableFolder<T> = { name: "", fullPath: "", subfolders: new Map(), files: [] };

  for (const item of items) {
    const raw = getPath(item);
    const isDir = raw.endsWith("/");
    const clean = isDir ? raw.slice(0, -1) : raw;
    const parts = clean.split("/").filter(Boolean);
    if (parts.length === 0) continue;

    let cur = root;
    let acc = "";
    for (let i = 0; i < parts.length - 1; i += 1) {
      const seg = parts[i];
      acc = acc ? `${acc}/${seg}` : seg;
      let next = cur.subfolders.get(seg);
      if (!next) {
        next = { name: seg, fullPath: acc, subfolders: new Map(), files: [] };
        cur.subfolders.set(seg, next);
      }
      cur = next;
    }

    const leaf = parts[parts.length - 1];
    cur.files.push({
      kind: "file",
      name: isDir ? `${leaf}/` : leaf,
      fullPath: raw,
      parentFolder: acc,
      item,
    });
  }

  const topFolders = Array.from(root.subfolders.values())
    .map((sub) => finalizeFolder(sub, compactMiddle))
    .sort((a, b) => a.name.localeCompare(b.name));
  const topFiles = [...root.files].sort((a, b) => a.name.localeCompare(b.name));
  return [...topFolders, ...topFiles];
}

export function flattenFileTree<T>(
  nodes: FileTreeNode<T>[],
  collapsed: Record<string, boolean>,
  prefixKey = "",
  depth = 0,
): FlatTreeRow<T>[] {
  const out: FlatTreeRow<T>[] = [];
  for (const node of nodes) {
    if (node.kind === "folder") {
      const key = prefixKey ? `${prefixKey}:${node.fullPath}` : node.fullPath;
      out.push({
        kind: "folder",
        key,
        depth,
        name: node.name,
        fullPath: node.fullPath,
        fileCount: node.fileCount,
        allItems: node.allItems,
      });
      if (!collapsed[key]) {
        out.push(...flattenFileTree(node.children, collapsed, prefixKey, depth + 1));
      }
    } else {
      const key = prefixKey ? `${prefixKey}:${node.fullPath}` : node.fullPath;
      out.push({
        kind: "file",
        key,
        depth,
        name: node.name,
        fullPath: node.fullPath,
        parentFolder: node.parentFolder,
        item: node.item,
      });
    }
  }
  return out;
}

export function collectFolderKeys<T>(nodes: FileTreeNode<T>[], prefixKey = ""): string[] {
  const keys: string[] = [];
  for (const node of nodes) {
    if (node.kind === "folder") {
      const key = prefixKey ? `${prefixKey}:${node.fullPath}` : node.fullPath;
      keys.push(key, ...collectFolderKeys(node.children, prefixKey));
    }
  }
  return keys;
}
