// Extension-created grep/find tools. The execute path is Pi's own tool
// definition, so it resolves rg/fd exactly the way the native tools do.
import {
  createFindToolDefinition,
  createGrepToolDefinition,
} from "@earendil-works/pi-coding-agent";

const tick = () => new Promise(resolve => setTimeout(resolve, 25));

export default async pi => {
  // Optional async registration: Pi finishes loading the extension before the
  // first turn, so the tools must be there either way.
  if (process.env.MANAGED_SEARCH_ASYNC === "1") await tick();
  const cwd = process.cwd();
  pi.registerTool({...createGrepToolDefinition(cwd), name: "jsgrep", label: "jsgrep"});
  pi.registerTool({...createFindToolDefinition(cwd), name: "jsfind", label: "jsfind"});
};
