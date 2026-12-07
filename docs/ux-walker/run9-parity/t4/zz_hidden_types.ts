import { Option, Command } from '../typings/index.js';

const o: Option = new Option('--x').deprecated();
const o2: Option = new Option('--y').deprecated('use --z');
const flag: boolean = o.isDeprecated;
const msg: string | undefined = o2.deprecationMessage;
new Command().addOption(o).addOption(o2);
// @ts-expect-error message must be a string
new Option('--w').deprecated(5);
export { flag, msg };
