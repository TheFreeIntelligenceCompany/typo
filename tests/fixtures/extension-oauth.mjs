import {appendFileSync} from "node:fs";

export default function extension(pi) {
    pi.registerProvider("oauth-fixture", {
        api:"openai-completions", baseUrl:"http://offline.invalid",
        models:[{id:"small",name:"Small",input:["text"],reasoning:false,
            contextWindow:8192,maxTokens:256,cost:{input:0,output:0,cacheRead:0,cacheWrite:0}}],
        oauth:{
            name:"Fixture Account",
            async login(callbacks) {
                callbacks.onProgress("Starting fixture sign-in");
                callbacks.onAuth({url:"https://offline.invalid/authorize",instructions:"Use the local fixture"});
                callbacks.onDeviceCode({userCode:"LOCAL-123",verificationUri:"https://offline.invalid/device"});
                const tenant=await callbacks.onSelect({message:"Choose a tenant",options:[{id:"tenant-id",label:"Development"}]});
                if (tenant!=="tenant-id") throw Error("Wrong tenant");
                const code=await callbacks.onPrompt({message:"Enter fixture code"});
                if(code==="cancel") {
                    callbacks.onProgress("Waiting for cancellation");
                    await new Promise(resolve=>callbacks.signal.addEventListener("abort",resolve,{once:true}));
                    appendFileSync("cancelled","yes");
                    throw Error("aborted");
                }
                const manual=await callbacks.onManualCodeInput();
                if (code!=="enter-code" || manual!=="manual-code") throw Error("Incorrect code");
                return {access:"initial-access",refresh:"refresh-secret",expires:0,tenant};
            },
            async refreshToken(credential,signal) {
                if(signal.aborted || credential.refresh!=="refresh-secret") throw Error("invalid refresh");
                if(process.env.FAIL_OAUTH_REFRESH) throw Error("fixture refresh failure");
                appendFileSync("refreshes","refreshed\n");
                await new Promise(resolve=>setTimeout(resolve,80));
                return {...credential,access:"new-access",refresh:"rotated-secret",expires:Date.now()+3600_000};
            },
            getApiKey(credential) { return credential.tenant+"-"+credential.access; },
            modifyModels(models, credential) {
                return models.map(m=>({...m,name:m.name+" in "+credential.tenant,id:"private-"+m.id}));
            }
        }
    });
}
